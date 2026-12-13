//! Helpers shared by the test modules of `tests/it` (`mod common;` in its `main.rs`).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

/// The repository root.
pub fn root() -> PathBuf {
    manifest_dir().join("../..").canonicalize().expect("repo root")
}

/// The one missing-interpreter text every python-running check uses.
pub const NO_PYTHON: &str = "no python (tried python3, python, py -3)";

/// A python interpreter found by [`python`]: a program plus any launcher prefix (`py -3` on Windows).
#[derive(Clone, Copy, Debug)]
pub struct Py {
    program: &'static str,
    prefix: &'static [&'static str],
}

impl Py {
    /// A command running this interpreter (the caller adds its arguments and script).
    pub fn command(self) -> Command {
        let mut cmd = Command::new(self.program);
        cmd.args(self.prefix);
        cmd
    }
}

/// The python that runs the compare scripts, or `None` when there is none: `python3`, then `python`, then
/// `py -3` (Windows). A candidate counts only when `--version` prints a Python 3 version.
pub fn python() -> Option<Py> {
    let probe = |program: &'static str, prefix: &'static [&'static str]| {
        let out = Command::new(program).args(prefix).arg("--version").output().ok()?;
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        out.status.success().then_some(Py { program, prefix }).filter(|_| text.contains("Python 3"))
    };
    probe("python3", &[]).or_else(|| probe("python", &[])).or_else(|| probe("py", &["-3"]))
}

/// A JSON file, panicking with its path when it is missing or malformed.
pub fn read_json(p: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The bytes of `reference/maps/<name>.osu`.
pub fn map_bytes(name: &str) -> Vec<u8> {
    std::fs::read(root().join("reference/maps").join(format!("{name}.osu"))).unwrap()
}

/// A command that runs the real game muted (`--mute`), on a settings file of its own in a fresh temp folder, never
/// the player's: a test must not read (or be changed by) the player's settings. `settings_json` is explicit JSON;
/// `"beatmap_skins": true` is added unless the JSON sets it. Returns the command and the temp folder guarding the
/// settings file: keep the guard alive until the run is done, dropping it deletes the file.
pub fn game_command_with(settings_json: &str) -> (Command, tempfile::TempDir) {
    let mut value: serde_json::Value = serde_json::from_str(settings_json).expect("the game's settings JSON parses");
    if let Some(obj) = value.as_object_mut() {
        obj.entry("beatmap_skins").or_insert_with(|| serde_json::Value::Bool(true));
    }
    let dir = tempfile::tempdir().expect("a temp folder for the game's settings");
    let file = dir.path().join("settings.json");
    std::fs::write(&file, value.to_string()).unwrap_or_else(|e| panic!("cannot write {}: {e}", file.display()));
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_osu-app"));
    cmd.arg("--mute").env("OSU_RS_SETTINGS", &file);
    (cmd, dir)
}

/// [`game_command_with`] with only the default explicit setting: `"beatmap_skins": true`.
pub fn game_command() -> (Command, tempfile::TempDir) {
    game_command_with("{}")
}
/// Fails the test, or with `OSU_RS_ALLOW_SKIP=1` prints SKIPPED and returns `true`.
pub fn missing(what: &str) -> bool {
    skipped!("{what}");
    true
}

/// The golden JSON at `rel` (a path under the repository root, e.g. `reference/golden/ui/events/esc-pause.json`),
/// or `None` when it is missing (said through `skipped!`, so a missing golden fails unless skipping is allowed).
pub fn golden(rel: &str) -> Option<serde_json::Value> {
    let p = root().join(rel);
    if !p.exists() {
        skipped!("{} is missing", p.display());
        return None;
    }
    Some(read_json(&p))
}

/// Run only this test in a separate process with disposable settings and data
/// roots. No process-global settings changes reach a sibling under cargo test.
pub fn isolated_home(test: &str, body: impl FnOnce(&Path)) {
    const CHILD: &str = "OSU_RS_TEST_TEMP_HOME";
    let Some(home) = std::env::var_os(CHILD) else {
        let tmp = tempfile::tempdir().unwrap();
        let p = tmp.path();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--nocapture"])
            .env("OSU_RS_ASSETS", root().join(".assets/lazer"))
            .env("OSU_RS_CLASSIC", root().join(".assets/lazer-classic"))
            .env(CHILD, p).env("HOME", p).env("APPDATA", p).env("LOCALAPPDATA", p).env("XDG_DATA_HOME", p)
            .env("OSU_RS_SETTINGS", p.join("settings.json")).env("OSU_RS_NO_LAZER", "1").env_remove("OSU_RS_SONGS")
            .status().unwrap();
        assert!(status.success() && p.join("passed").is_file());
        return;
    };
    let p = Path::new(&home);
    body(p);
    std::fs::write(p.join("passed"), b"ok").unwrap();
}
