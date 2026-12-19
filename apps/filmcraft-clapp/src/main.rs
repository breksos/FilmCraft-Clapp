//! FilmCraft as a clapp: one binary, two roles.
//!
//! `filmcraft app` is what Clatch launches: it starts the FilmCraft editor window, holds the
//! Clatch control pipe, and serves the agent's CLI over clappkit's private socket.
//! `filmcraft <verb>` is the agent's CLI: each verb travels that socket to the running app,
//! which carries it to the editor over the editor's own control channel.
//!
//! Deliberately not `windows_subsystem = "windows"`: the CLI role needs a console, and
//! Clatch already spawns the app role with no console window.

mod app;
mod cli;
mod data;
mod link;
mod watch;

use clappkit::role::Role;

/// The app id in clatch.json.
pub const APP_ID: &str = "ai.storyteller.filmcraft";
/// `connector.cli` in clatch.json: the name of the ipc socket both roles derive.
pub const CLI: &str = "filmcraft";
/// The one signal the app emits, with its type: must equal `connector.signals` in clatch.json.
pub const SIGNAL_CHANGED: &str = "changed";

fn main() {
    match clappkit::role::role() {
        Role::Cli(args) => {
            let rt = runtime();
            rt.block_on(cli::run(args));
        }
        // `Ok(true)`: we were started bare, Clatch is relaunching the installed copy.
        Role::App => match clappkit::bootstrap(APP_ID) {
            Ok(true) => {}
            Ok(false) => {
                let rt = runtime();
                rt.block_on(app::run(std::env::args().skip(2).collect()));
            }
            Err(e) => die(&e.to_string()),
        },
    }
}

fn runtime() -> tokio::runtime::Runtime {
    match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(e) => die(&format!("cannot start a runtime: {e}")),
    }
}

/// One of FilmCraft's own programs (`filmcraft`, the editor; `filmcraft-cli`, the headless
/// engine). In a depot they sit in `editor/` beside `bin/` (macOS: `editor/` beside this binary
/// inside the .app bundle); in a dev build, beside this binary
/// in `target/<profile>/`. `FILMCRAFT_CLAPP_EDITOR_DIR` overrides both.
pub fn locate(name: &str) -> Result<std::path::PathBuf, String> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("FILMCRAFT_CLAPP_EDITOR_DIR") {
        dirs.push(std::path::PathBuf::from(dir));
    }
    if let Some(bin) = std::env::current_exe().ok().and_then(|e| e.parent().map(std::path::Path::to_path_buf)) {
        if let Some(root) = bin.parent() {
            dirs.push(root.join("editor"));
        }
        // The macOS depot: bin/FilmCraft.app/Contents/MacOS/{filmcraft, editor/}.
        dirs.push(bin.join("editor"));
        dirs.push(bin);
    }
    // In a depot `bin/filmcraft` is this very binary; never mistake it for the editor.
    let me = std::env::current_exe().ok().and_then(|e| e.canonicalize().ok());
    dirs.iter()
        .map(|d| d.join(&file))
        .find(|p| p.is_file() && p.canonicalize().ok() != me)
        .ok_or_else(|| format!("{file} was not found (looked in {})", dirs.iter().map(|d| d.display().to_string()).collect::<Vec<_>>().join(", ")))
}

pub fn die(msg: &str) -> ! {
    eprintln!("{CLI}: {msg}");
    std::process::exit(1)
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    fn manifest() -> Value {
        serde_json::from_str(include_str!("../../../clatch.json")).unwrap()
    }

    #[test]
    fn the_code_and_the_manifest_name_the_same_app() {
        let m = manifest();
        assert_eq!(m["id"], super::APP_ID);
        assert_eq!(m["connector"]["cli"], super::CLI);
        assert_eq!(m["launch"]["args"], serde_json::json!(["app"]));
    }

    #[test]
    fn the_emitted_signal_is_the_declared_one() {
        let signals = manifest()["connector"]["signals"].clone();
        assert_eq!(signals, serde_json::json!([{"id": super::SIGNAL_CHANGED, "type": "context"}]));
    }
}
