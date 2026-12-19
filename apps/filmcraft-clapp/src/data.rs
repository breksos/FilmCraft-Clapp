//! Where the editor keeps its state when it runs as a clapp.
//!
//! Under Clatch the editor's data folder is `<CLATCH_DATA_DIR>/editor`, handed to it as
//! `FILMCRAFT_DATA_DIR`: preferences, workspaces, presets, recovery journal, logs, media cache
//! and models all follow it. The first time that folder is wanted, the person's settings are
//! copied in from FilmCraft's ordinary folder so the clapp does not start from a blank profile.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

/// The editor's data folder under Clatch: `<CLATCH_DATA_DIR>/editor`, only when that variable is
/// an absolute path. Anything else (unset, empty, relative) leaves the editor's own default.
pub fn editor_dir(clatch_data_dir: Option<OsString>) -> Option<PathBuf> {
    let dir = PathBuf::from(clatch_data_dir.filter(|v| !v.is_empty())?);
    dir.is_absolute().then(|| dir.join("editor"))
}

/// FilmCraft's ordinary per-user data folder (what the editor uses without `FILMCRAFT_DATA_DIR`).
pub fn normal_dir(env: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let var = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if cfg!(target_os = "macos") {
        return var("HOME").map(|h| h.join("Library/Application Support/FilmCraft"));
    }
    if cfg!(windows) {
        return var("APPDATA").map(|h| h.join("FilmCraft"));
    }
    var("XDG_DATA_HOME").map(|d| d.join("filmcraft")).or_else(|| var("HOME").map(|h| h.join(".local/share/filmcraft")))
}

/// Folders copied by [`seed`]; top-level `*.json` files (preferences, workspaces, presets) too.
/// Logs, the media cache and downloaded models are left behind on purpose.
const SEEDED_DIRS: &[&str] = &["Recovery", "Effect Presets", "Keyboard Shortcuts"];

/// First run only: when `dest` does not exist, copy the person's settings from `source` into it.
/// Nothing in `source` is moved or deleted. The copy is made in a temporary sibling and renamed
/// at the end, so a failure never leaves a half-filled `dest`. Returns whether it copied.
pub fn seed(source: &Path, dest: &Path) -> io::Result<bool> {
    if dest.exists() || !source.is_dir() {
        return Ok(false);
    }
    let parent = dest.parent().ok_or_else(|| io::Error::other("the data folder has no parent"))?;
    std::fs::create_dir_all(parent)?;
    let mut name = dest.file_name().unwrap_or_default().to_os_string();
    name.push(".seeding");
    let tmp = parent.join(name);
    let _ = std::fs::remove_dir_all(&tmp);
    let copied = copy_settings(source, &tmp).and_then(|()| std::fs::rename(&tmp, dest));
    if copied.is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    copied.map(|()| true)
}

fn copy_settings(source: &Path, tmp: &Path) -> io::Result<()> {
    std::fs::create_dir_all(tmp)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let (name, kind) = (entry.file_name(), entry.file_type()?);
        let wanted = if kind.is_dir() {
            SEEDED_DIRS.iter().any(|d| name == *d)
        } else {
            kind.is_file() && Path::new(&name).extension().is_some_and(|e| e.eq_ignore_ascii_case("json"))
        };
        if wanted {
            copy_into(&entry.path(), &tmp.join(&name))?;
        }
    }
    Ok(())
}

/// Copy a file or a folder tree; symbolic links are skipped.
fn copy_into(from: &Path, to: &Path) -> io::Result<()> {
    let kind = std::fs::symlink_metadata(from)?.file_type();
    if kind.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_into(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else if kind.is_file() {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("filmcraft-clapp-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn abs(tail: &str) -> OsString {
        let root = if cfg!(windows) { r"C:\clatch" } else { "/clatch" };
        PathBuf::from(root).join(tail).into_os_string()
    }

    #[test]
    fn only_an_absolute_clatch_folder_moves_the_editor() {
        let dir = editor_dir(Some(abs("data"))).unwrap();
        assert!(dir.is_absolute() && dir.starts_with(abs("data")));
        assert_ne!(dir, PathBuf::from(abs("data")), "a subfolder, not the clapp's own folder");
        assert_eq!(editor_dir(None), None);
        assert_eq!(editor_dir(Some(OsString::new())), None);
        assert_eq!(editor_dir(Some("relative/dir".into())), None);
    }

    #[test]
    fn the_first_run_copies_settings_and_recovery_but_not_caches() {
        let src = scratch("src");
        let out = scratch("out");
        fs::write(src.join("preferences.json"), "p").unwrap();
        fs::write(src.join("workspaces.json"), "w").unwrap();
        fs::create_dir_all(src.join("Recovery/s1")).unwrap();
        fs::write(src.join("Recovery/s1/snapshot.fcproj"), "r").unwrap();
        fs::create_dir_all(src.join("Logs")).unwrap();
        fs::write(src.join("Logs/a.log"), "l").unwrap();
        fs::create_dir_all(src.join("Media Cache")).unwrap();
        fs::create_dir_all(src.join("models")).unwrap();
        let dest = out.join("editor");

        assert!(seed(&src, &dest).unwrap());
        assert_eq!(fs::read_to_string(dest.join("preferences.json")).unwrap(), "p");
        assert_eq!(fs::read_to_string(dest.join("Recovery/s1/snapshot.fcproj")).unwrap(), "r");
        for left_behind in ["Logs", "Media Cache", "models"] {
            assert!(!dest.join(left_behind).exists(), "{left_behind} must not be copied");
        }
        assert!(src.join("preferences.json").is_file() && src.join("Logs/a.log").is_file(), "the source is untouched");
        assert!(!out.join("editor.seeding").exists(), "no temporary folder is left");
        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn an_existing_folder_is_never_touched_again() {
        let src = scratch("again-src");
        let out = scratch("again-out");
        fs::write(src.join("preferences.json"), "new").unwrap();
        let dest = out.join("editor");
        fs::create_dir_all(&dest).unwrap();
        fs::write(dest.join("preferences.json"), "mine").unwrap();
        assert!(!seed(&src, &dest).unwrap());
        assert_eq!(fs::read_to_string(dest.join("preferences.json")).unwrap(), "mine");
        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn no_source_means_no_folder_is_made() {
        let out = scratch("none");
        assert!(!seed(&out.join("missing"), &out.join("editor")).unwrap());
        assert!(!out.join("editor").exists());
        let _ = fs::remove_dir_all(&out);
    }

    #[test]
    fn a_leftover_temporary_folder_from_a_dead_run_is_replaced() {
        let src = scratch("stale-src");
        let out = scratch("stale-out");
        fs::write(src.join("preferences.json"), "p").unwrap();
        fs::create_dir_all(out.join("editor.seeding")).unwrap();
        fs::write(out.join("editor.seeding/junk.json"), "old").unwrap();
        let dest = out.join("editor");
        assert!(seed(&src, &dest).unwrap());
        assert!(dest.join("preferences.json").is_file());
        assert!(!dest.join("junk.json").exists());
        assert!(!out.join("editor.seeding").exists());
        let _ = fs::remove_dir_all(&src);
        let _ = fs::remove_dir_all(&out);
    }
}
