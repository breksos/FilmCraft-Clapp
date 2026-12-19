//! The agent's CLI. `filmcraft help` is its only manual: a verb missing from HELP does not
//! exist as far as an agent is concerned, and every verb here is declared in clatch.json.

use crate::CLI;
use serde_json::{Map, Value, json};
use std::path::Path;

const HELP: &str = "\
filmcraft: drive the FilmCraft video editor that is open on the human's screen.

The human edits in the FilmCraft window; you edit the same project through these verbs, and
every change shows in the window at once. Everything the menus and panels can do is an
engine command: find it with `commands`, read its parameters with `describe`, run it with
`exec`.

usage:
  filmcraft status                      editor running?, project name, path, unsaved, agents
  filmcraft inspect [project|sequence|ui]
                                        the bins and items / the active sequence's tracks and
                                        clips / the window's state (default: sequence)
  filmcraft commands [filter] [--json]  list engine commands (id, label, shortcut, params)
  filmcraft describe <command-id>       one command's full description and parameters
  filmcraft exec <command-id> [key=value ...|'<json>'] [--timeout <s>]
                                        run an engine command, e.g.
                                          filmcraft exec sequence.addEdit seconds=3
                                          filmcraft exec clip.speed '{\"clips\":[4],\"percent\":50}'
                                        values parse as JSON when they can (3, true, [1,2]);
                                        dotted keys nest (color.r=1)
  filmcraft open <project>              open a project file in the window
  filmcraft import <file> [file ...]    import media into the project
  filmcraft save [path]                 save the project (to path: save as)
  filmcraft play | stop                 start or stop playback in the Program monitor
  filmcraft screenshot <out.png> [panel]
                                        a PNG of the whole window, or one panel - look at it
                                        to check visual work
  filmcraft say \"<text>\"                show the human a line in the status bar
  filmcraft focus                       bring the FilmCraft window to the front
  filmcraft control <method> ['<json>'|key=value ...] [--timeout <s>]
                                        a raw control-channel request (ui.elements, ui.click,
                                        ui.key, ui.set, perf.stats, ...) for what has no verb
  filmcraft headless <args ...>         run FilmCraft's headless engine CLI on project files,
                                        no window involved (render, probe, export, exec
                                        --project p.fcproj ...); `filmcraft headless help`
  filmcraft close                       quit the window (unsaved work stays in FilmCraft's
                                        recovery journal; `save` first to keep it)
  filmcraft help                        this help

Paths are resolved against your working directory. Long jobs (export, transcription) may
return a job; poll it with `filmcraft exec jobs.list`.

These verbs reach the app over a local socket, which a sandbox blocks. If one fails that
way, run it again with escalated permissions.

You do not poll for the human's work: Clatch tells you with the `changed` signal (context)
when they have edited the project and paused. Read what changed with `filmcraft inspect`.";

pub async fn run(args: Vec<String>) {
    let verb = args.first().map(String::as_str).unwrap_or("help");
    let (rest, opts) = split_opts(args.get(1..).unwrap_or_default());
    let req = match verb {
        "help" | "-h" | "--help" => {
            println!("{HELP}");
            std::process::exit(0);
        }
        "headless" => headless(&rest),
        "status" => json!({"op": "status"}),
        "close" => json!({"op": "quit"}),
        "inspect" => inspect(&rest),
        "commands" | "describe" => {
            let list = request(verb, call("engine.commands", json!({}), &opts)).await;
            commands(verb, list, &rest, &opts)
        }
        "exec" => {
            let id = rest.first().unwrap_or_else(|| usage("exec <command-id> [key=value ...]"));
            call("engine.execute", json!({"command": id, "params": params(&rest[1..])}), &opts)
        }
        "open" => exec("file.open", json!({"path": abs(one(&rest, "open <project>"))}), &opts),
        "import" => {
            if rest.is_empty() {
                usage("import <file> [file ...]");
            }
            exec("file.import", json!({"paths": rest.iter().map(|p| abs(p)).collect::<Vec<_>>()}), &opts)
        }
        "save" => exec("file.save", rest.first().map_or_else(|| json!({}), |p| json!({"path": abs(p)})), &opts),
        "play" | "stop" => call("ui.playback", json!({"action": verb}), &opts),
        "screenshot" => {
            let mut p = json!({"path": abs(one(&rest, "screenshot <out.png> [panel]"))});
            if let Some(panel) = rest.get(1) {
                p["panel"] = json!(panel);
            }
            call("ui.screenshot", p, &opts)
        }
        "say" => {
            if rest.is_empty() {
                usage("say \"<text>\"");
            }
            call("ui.set", json!({"status": rest.join(" ")}), &opts)
        }
        "focus" => call("ui.focus", json!({}), &opts),
        "control" => {
            let method = rest.first().unwrap_or_else(|| usage("control <method> ['<json>'|key=value ...]"));
            call(method, params(&rest[1..]), &opts)
        }
        other => fail(&format!("unknown command `{other}` (try: {CLI} help)")),
    };
    print(&request(verb, req).await);
}

#[derive(Default)]
struct Opts {
    timeout: Option<u64>,
    json: bool,
}

/// `--timeout <s>` and `--json` may appear anywhere; everything else is positional.
fn split_opts(args: &[String]) -> (Vec<String>, Opts) {
    let mut rest = Vec::new();
    let mut opts = Opts::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => opts.json = true,
            "--timeout" => {
                let v = it.next().and_then(|v| v.parse().ok()).unwrap_or_else(|| usage("--timeout needs seconds"));
                opts.timeout = Some(v);
            }
            _ => rest.push(a.clone()),
        }
    }
    (rest, opts)
}

fn call(method: &str, params: Value, opts: &Opts) -> Value {
    let mut req = json!({"op": "call", "method": method, "params": params});
    if let Some(t) = opts.timeout {
        req["timeout"] = json!(t);
    }
    req
}

fn exec(command: &str, params: Value, opts: &Opts) -> Value {
    call("engine.execute", json!({"command": command, "params": params}), opts)
}

fn inspect(rest: &[String]) -> Value {
    let opts = Opts::default();
    match rest.first().map(String::as_str).unwrap_or("sequence") {
        "project" => exec("project.inspect", json!({}), &opts),
        "sequence" => exec("sequence.inspect", json!({}), &opts),
        "ui" => call("ui.inspect", json!({}), &opts),
        other => usage(&format!("inspect: unknown `{other}` (project | sequence | ui)")),
    }
}

/// `commands` filters the list here; `describe` picks one entry from it.
fn commands(verb: &str, list: Value, rest: &[String], opts: &Opts) -> ! {
    let list = list.as_array().cloned().unwrap_or_default();
    if verb == "describe" {
        let id = one(rest, "describe <command-id>");
        match list.iter().find(|c| c["id"] == id) {
            Some(c) => print(c),
            None => fail(&format!("unknown command `{id}` (try `{CLI} commands {id}`)")),
        }
    }
    let f = rest.first().map(|s| s.to_ascii_lowercase()).unwrap_or_default();
    let hit = |c: &&Value| {
        let s = |k: &str| c[k].as_str().unwrap_or("").to_ascii_lowercase();
        f.is_empty() || s("id").contains(&f) || s("label").contains(&f)
    };
    let list: Vec<Value> = list.iter().filter(hit).cloned().collect();
    if opts.json {
        print(&Value::Array(list));
    }
    for c in &list {
        let s = |k: &str| c[k].as_str().unwrap_or("").to_string();
        println!("{:<32} {:<34} {:<14} {}", s("id"), s("label"), s("shortcut"), s("params"));
    }
    std::process::exit(0)
}

/// Run FilmCraft's own headless CLI with the agent's arguments and its exit code.
fn headless(rest: &[String]) -> ! {
    let bin = crate::locate("filmcraft-cli").unwrap_or_else(|e| fail(&e));
    match std::process::Command::new(bin).args(rest).status() {
        Ok(s) => std::process::exit(s.code().unwrap_or(1)),
        Err(e) => fail(&format!("cannot run the headless engine: {e}")),
    }
}

/// Send one request to the running app; its `result`, or exit with its error.
async fn request(verb: &str, mut req: Value) -> Value {
    // Who is calling: Clatch puts the agent's id in its shell.
    if let Some(agent) = std::env::var("CLATCH_AGENT_ID").ok().filter(|s| !s.is_empty()) {
        req["agent"] = json!(agent);
    }
    match clappkit::ipc::request(CLI, &req).await {
        Ok(v) if v.get("ok") == Some(&Value::Bool(true)) => v.get("result").cloned().unwrap_or(Value::Null),
        Ok(v) => fail(&explain(verb, v.get("error").and_then(Value::as_str).unwrap_or("rejected"))),
        Err(e) => fail(&e.to_string()),
    }
}

/// Command params: one JSON object, or `key=value` pairs (dotted keys nest: `color.r=1`).
fn params(rest: &[String]) -> Value {
    if let [one] = rest
        && one.trim_start().starts_with('{')
    {
        return serde_json::from_str(one).unwrap_or_else(|e| usage(&format!("params JSON: {e}")));
    }
    let mut m = Map::new();
    for kv in rest {
        let (k, v) = kv.split_once('=').unwrap_or_else(|| usage(&format!("expected key=value, got `{kv}`")));
        insert_dotted(&mut m, k, serde_json::from_str(v).unwrap_or_else(|_| Value::String(v.to_string())));
    }
    Value::Object(m)
}

fn insert_dotted(m: &mut Map<String, Value>, key: &str, v: Value) {
    match key.split_once('.') {
        None => {
            m.insert(key.to_string(), v);
        }
        Some((head, tail)) => {
            let e = m.entry(head.to_string()).or_insert_with(|| Value::Object(Map::new()));
            if !e.is_object() {
                *e = Value::Object(Map::new());
            }
            if let Value::Object(child) = e {
                insert_dotted(child, tail, v);
            }
        }
    }
}

/// The editor runs in another directory than the agent's shell, so paths travel absolute.
fn abs(p: &str) -> String {
    let path = Path::new(p);
    if path.is_absolute() {
        return p.to_string();
    }
    std::env::current_dir().map(|d| d.join(path).display().to_string()).unwrap_or_else(|_| p.to_string())
}

fn one<'a>(rest: &'a [String], usage_line: &str) -> &'a str {
    rest.first().map(String::as_str).unwrap_or_else(|| usage(usage_line))
}

fn print(v: &Value) -> ! {
    match v {
        Value::Null => println!("ok"),
        Value::String(s) => println!("{s}"),
        v => println!("{}", serde_json::to_string_pretty(v).unwrap_or_default()),
    }
    std::process::exit(0)
}

fn usage(msg: &str) -> ! {
    fail(&format!("usage: {CLI} {msg}"))
}

fn fail(msg: &str) -> ! {
    eprintln!("{CLI}: {msg}");
    std::process::exit(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn params_take_json_or_dotted_pairs() {
        assert_eq!(
            params(&s(&["seconds=3.5", "on=true", "color.r=1", "name=Selects"])),
            json!({"seconds": 3.5, "on": true, "color": {"r": 1}, "name": "Selects"})
        );
        assert_eq!(params(&s(&["{\"clips\":[4]}"])), json!({"clips": [4]}));
        assert_eq!(params(&[]), json!({}));
    }

    #[test]
    fn options_are_lifted_out_of_the_positionals() {
        let (rest, o) = split_opts(&s(&["sequence.addEdit", "--timeout", "30", "seconds=3", "--json"]));
        assert_eq!(rest, s(&["sequence.addEdit", "seconds=3"]));
        assert_eq!(o.timeout, Some(30));
        assert!(o.json);
    }

    #[test]
    fn relative_paths_travel_absolute() {
        assert!(Path::new(&abs("clip.mov")).is_absolute());
    }

    /// Every verb the help documents is declared in clatch.json, and nothing else is.
    #[test]
    fn the_help_and_the_manifest_agree() {
        let manifest: Value = serde_json::from_str(include_str!("../../../clatch.json")).unwrap();
        let declared: Vec<&str> = manifest["connector"]["commands"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        for verb in &declared {
            assert!(HELP.contains(&format!("filmcraft {verb}")) || HELP.contains(&format!("| {verb}")), "`{verb}` is declared but not in the help");
        }
        for line in HELP.lines().filter_map(|l| l.trim_start().strip_prefix("filmcraft ")) {
            let verb = line.split_whitespace().next().unwrap();
            assert!(verb == "help" || declared.contains(&verb), "`{verb}` is in the help but not declared");
        }
    }
}

/// The engine's refusal, with the CLI's own way out where the engine names a menu action.
fn explain(verb: &str, error: &str) -> String {
    if verb == "save" && error.contains("no path") {
        return format!("this project has never been saved: run `{CLI} save <path>` with a project file path, e.g. `{CLI} save cut.fcproj`");
    }
    error.to_string()
}

#[cfg(test)]
mod explain_tests {
    use super::*;

    #[test]
    fn saving_a_never_saved_project_names_the_working_command() {
        let said = explain("save", "file.save: no path (use Save As)");
        assert!(said.contains("filmcraft save <path>"), "{said}");
        assert!(!said.contains("Save As"));
    }

    #[test]
    fn other_refusals_pass_through_unchanged() {
        assert_eq!(explain("exec", "no path"), "no path");
        assert_eq!(explain("save", "disk full"), "disk full");
    }
}
