//! The app role: start the FilmCraft editor, register with Clatch, serve the agent's CLI.
//!
//! The editor is the existing egui window, run as a child with its control channel on a fresh
//! loopback port and a fresh token that only this process knows. This process is the clapp
//! Clatch sees: it lives exactly as long as the editor window does.

use crate::data;
use crate::link::{self, Link};
use crate::watch::{Seen, Watch};
use crate::{CLI, die};
use clappkit::Control;
use serde_json::{Value, json};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long the editor may take to open its window and answer.
const STARTUP: Duration = Duration::from_secs(120);
/// The default deadline for one agent call; `--timeout` on the CLI overrides it.
const CALL: Duration = Duration::from_secs(600);
const POLL: Duration = Duration::from_secs(1);
const QUICK: Duration = Duration::from_secs(5);

type Editor = Arc<Mutex<Option<Child>>>;

#[derive(Clone)]
struct Ctx {
    link: Link,
    watch: Arc<tokio::sync::Mutex<Watch>>,
    control: Control,
    pid: u32,
}

/// `extra` is whatever followed `app` on the command line: passed to the editor, so
/// `filmcraft app project.fcproj` opens that project.
pub async fn run(extra: Vec<String>) {
    let editor_bin = crate::locate("filmcraft").unwrap_or_else(|e| die(&e));
    let port = link::free_port().unwrap_or_else(|e| die(&e));
    let token = link::new_token().unwrap_or_else(|e| die(&e));
    let link = Link::new(port, token.clone());
    let editor: Editor = Arc::new(Mutex::new(None));

    let control = clappkit::connect_or_die_with(CLI, shutdown_hook(editor.clone(), link.clone())).await;

    let mut editor_cmd = Command::new(&editor_bin);
    // Under Clatch the editor keeps its state in <CLATCH_DATA_DIR>/editor, seeded once from the
    // person's ordinary FilmCraft folder. Standalone (no absolute CLATCH_DATA_DIR) it keeps its own.
    if let Some(dir) = data::editor_dir(std::env::var_os("CLATCH_DATA_DIR")) {
        if let Some(source) = data::normal_dir(|k| std::env::var_os(k)) {
            match data::seed(&source, &dir) {
                Ok(true) => eprintln!("{CLI}: copied your FilmCraft settings from {} to {}", source.display(), dir.display()),
                Ok(false) => {}
                Err(e) => eprintln!("{CLI}: could not copy your FilmCraft settings (starting without them): {e}"),
            }
        }
        editor_cmd.env("FILMCRAFT_DATA_DIR", dir);
    }
    let child = editor_cmd
        .arg("--control")
        .arg(port.to_string())
        .args(&extra)
        .env("FILMCRAFT_CONTROL_TOKEN", &token)
        .env_remove("FILMCRAFT_CONTROL_PORT")
        .env_remove("FILMCRAFT_CONTROL_TOKEN_FILE")
        .stdin(Stdio::null())
        .spawn()
        .unwrap_or_else(|e| die(&format!("cannot start the editor at {}: {e}", editor_bin.display())));
    let pid = child.id();
    *editor.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(child);

    wait_until_ready(&link, &editor).await;
    // Started with --control, the editor opens without taking focus; a launch should.
    let _ = link.call("ui.focus", json!({}), QUICK).await;

    let ctx = Ctx { link, watch: Arc::new(tokio::sync::Mutex::new(Watch::default())), control, pid };
    serve_cli(ctx.clone());
    tokio::spawn(watch_edits(ctx));

    // The editor's window is the app: when it closes, so do we, with its exit code.
    loop {
        if let Some(code) = exited(&editor) {
            std::process::exit(code);
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
}

/// `Some(exit code)` once the editor has exited.
fn exited(editor: &Editor) -> Option<i32> {
    let mut slot = editor.lock().ok()?;
    let child = slot.as_mut()?;
    match child.try_wait() {
        Ok(Some(status)) => Some(status.code().unwrap_or(0)),
        Ok(None) => None,
        Err(_) => Some(1),
    }
}

async fn wait_until_ready(link: &Link, editor: &Editor) {
    let started = Instant::now();
    loop {
        if let Some(code) = exited(editor) {
            die(&format!("the editor exited during startup (code {code})"));
        }
        if link.execute("project.inspect", json!({}), QUICK).await.is_ok() {
            return;
        }
        if started.elapsed() > STARTUP {
            kill(editor);
            die("the editor did not answer on its control channel in time");
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

fn kill(editor: &Editor) {
    if let Ok(mut slot) = editor.lock()
        && let Some(child) = slot.as_mut()
    {
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Clatch asked us to stop, or its pipe is gone: close the editor too, never strand it.
/// `app.quit` skips the save prompt; unsaved work stays in FilmCraft's recovery journal.
/// clappkit gives a hook one second before it exits regardless, hence the short waits.
fn shutdown_hook(editor: Editor, link: Link) -> clappkit::OnShutdown {
    Arc::new(move |cause| {
        eprintln!("{CLI}: shutting down ({cause})");
        if let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() {
            let _ = rt.block_on(link.call("app.quit", json!({}), Duration::from_millis(400)));
        }
        let deadline = Instant::now() + Duration::from_millis(400);
        while Instant::now() < deadline {
            if exited(&editor).is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        kill(&editor);
    })
}

fn serve_cli(ctx: Ctx) {
    tokio::spawn(async move {
        let handler = move |req: Value| {
            let ctx = ctx.clone();
            async move { handle(&ctx, req).await }
        };
        if let Err(e) = clappkit::ipc::serve(&clappkit::ipc::address(CLI), handler).await {
            eprintln!("{CLI}: the agent CLI is unreachable: {e}");
        }
    });
}

/// One CLI request: `{op: "call", method, params, timeout?}`, `{op: "status"}` or `{op: "quit"}`.
async fn handle(ctx: &Ctx, req: Value) -> Value {
    let op = req.get("op").and_then(Value::as_str).unwrap_or("");
    let reply = match op {
        "call" => agent_call(ctx, &req).await,
        "status" => status(ctx).await,
        "quit" => ctx.link.call("app.quit", json!({}), QUICK).await,
        other => Err(format!("unknown request `{other}`")),
    };
    match reply {
        Ok(result) => json!({"ok": true, "result": result}),
        Err(error) => json!({"ok": false, "error": error}),
    }
}

async fn agent_call(ctx: &Ctx, req: &Value) -> Result<Value, String> {
    let method = req.get("method").and_then(Value::as_str).ok_or("missing `method`")?;
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
    let deadline = req.get("timeout").and_then(Value::as_u64).map(Duration::from_secs).unwrap_or(CALL);
    ctx.watch.lock().await.agent_started();
    let result = ctx.link.call(method, params, deadline).await;
    let revision = seen(&ctx.link).await.ok().map(|s| s.revision);
    ctx.watch.lock().await.agent_finished(revision);
    result
}

async fn status(ctx: &Ctx) -> Result<Value, String> {
    let project = seen(&ctx.link).await?;
    let agents: Vec<Value> = ctx.control.roster().into_iter().map(|a| json!({"id": a.id, "name": a.name})).collect();
    Ok(json!({
        "editor": {"pid": ctx.pid, "running": true},
        "project": {"name": project.name, "path": project.path, "dirty": project.dirty, "revision": project.revision},
        "agents": agents,
        "underClatch": ctx.control.is_wired(),
        "droppedSignals": ctx.control.dropped_signals(),
    }))
}

async fn seen(link: &Link) -> Result<Seen, String> {
    let p = link.execute("project.inspect", json!({}), QUICK).await?;
    Ok(Seen {
        revision: p.get("revision").and_then(Value::as_u64).unwrap_or(0),
        name: p.get("name").and_then(Value::as_str).unwrap_or("").to_string(),
        path: p.get("path").and_then(Value::as_str).map(str::to_string),
        dirty: p.get("dirty").and_then(Value::as_bool).unwrap_or(false),
    })
}

/// Poll for the human's edits and send one `changed` (context) per settled burst.
async fn watch_edits(ctx: Ctx) {
    loop {
        tokio::time::sleep(POLL).await;
        let Ok(now) = seen(&ctx.link).await else { continue };
        let edit = ctx.watch.lock().await.observe(&now, Instant::now());
        if let Some(e) = edit {
            ctx.control.emit(
                crate::SIGNAL_CHANGED,
                Vec::new(),
                json!({
                    "what": "the human edited the project in FilmCraft",
                    "project": e.name,
                    "path": e.path,
                    "unsaved": e.dirty,
                    "revision": e.revision,
                    "read": "filmcraft inspect sequence",
                }),
            );
        }
    }
}
