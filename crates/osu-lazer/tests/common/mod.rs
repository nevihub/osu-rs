//! Helpers shared by the test binaries of this crate (`it` and `no_alloc` include this file as `mod common`). Needs `skipped!` in scope
//! (`tools/test-support/skip.rs`, included at the root of each binary before the `mod` lines).
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::process::Command;

pub fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

/// The repository root.
pub fn root() -> PathBuf {
    manifest_dir().join("../..")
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
    /// A command running this interpreter (the caller adds `-I` and the script).
    pub fn command(self) -> Command {
        let mut cmd = Command::new(self.program);
        cmd.args(self.prefix);
        cmd
    }
}

/// The python that runs the compare scripts, or `None` when there is none: `python3`, then `python`, then
/// `py -3` (Windows). A candidate counts only when `--version` prints a Python 3 version, so a Windows Store
/// stub (or a Python 2 named `python`) never passes as the interpreter.
pub fn python() -> Option<Py> {
    let probe = |program: &'static str, prefix: &'static [&'static str]| {
        let out = Command::new(program).args(prefix).arg("--version").output().ok()?;
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        out.status.success().then_some(Py { program, prefix }).filter(|_| text.contains("Python 3"))
    };
    probe("python3", &[]).or_else(|| probe("python", &[])).or_else(|| probe("py", &["-3"]))
}

/// `Some(py)` when a python and every path in `paths` are there. Otherwise names each missing prerequisite
/// through `skipped!` (so a missing generated test skin reads as that file, not as "python or the lazer
/// assets") and returns `None`; the caller returns after it, the `OSU_RS_ALLOW_SKIP=1` path.
pub fn python_and_files(paths: &[PathBuf]) -> Option<Py> {
    let mut missing: Vec<String> = Vec::new();
    let py = python();
    if py.is_none() {
        missing.push(NO_PYTHON.into());
    }
    for p in paths {
        if !p.exists() {
            missing.push(p.display().to_string());
        }
    }
    if !missing.is_empty() {
        skipped!("missing prerequisites: {}", missing.join(", "));
        return None;
    }
    py
}

/// Runs `args` under python (`-I`, in the repository root): `(passed, stdout + stderr)`. No python is a failure, never a pass.
pub fn python_run(args: &[&str]) -> Option<(bool, String)> {
    let py = python().expect(NO_PYTHON);
    let out = py.command().arg("-I").args(args).current_dir(root()).output().expect("python runs");
    Some((out.status.success(), format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr))))
}

/// A temp folder unique to this call (`osu-lazer-<tag>-<pid>-<counter>[-<name>]`). The counter (and the pid)
/// keep two checks in one process from sharing a folder: under `cargo test` the tests of one binary run as
/// threads of one process, and a sibling removing the shared folder made another's compare tool report its
/// inputs missing (`golden.json` not found) even though this check had just written them.
fn unique_temp_dir(tag: &str, name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    loop {
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(if name.is_empty() {
            format!("osu-lazer-{tag}-{}-{n}", std::process::id())
        } else {
            format!("osu-lazer-{tag}-{}-{n}-{name}", std::process::id())
        });
        // A recycled PID can leave an old dump at this path. Only clean up directories we created.
        match std::fs::create_dir(&dir) {
            Ok(()) => return dir,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => panic!("create {}: {e}", dir.display()),
        }
    }
}

/// Owns the files for a single comparison. This also covers early returns and expected panics.
/// Set OSU_LAZER_KEEP_DUMPS to inspect the output after the test.
pub struct TestOutput(PathBuf);

impl TestOutput {
    pub fn new(tag: &str) -> Self {
        Self(unique_temp_dir(tag, ""))
    }
}

impl std::ops::Deref for TestOutput {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for TestOutput {
    fn drop(&mut self) {
        if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
            eprintln!("test output in {}", self.display());
        } else if let Err(e) = std::fs::remove_dir_all(&self.0) {
            eprintln!("could not remove {}: {e}", self.display());
        }
    }
}

/// A per-test temp folder, unique to this call (see `unique_temp_dir`).
pub fn out_dir(tag: &str, name: &str) -> PathBuf {
    unique_temp_dir(tag, name)
}

/// Runs `args` under `py` (`-I`): `Ok(stdout + stderr)` when python succeeded, `Err(..)` otherwise.
pub fn run(py: Py, args: &[&Path]) -> Result<String, String> {
    let out = py.command().arg("-I").args(args).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if out.status.success() { Ok(text) } else { Err(text) }
}

/// The golden JSON at `path`, or `None` (after `skipped!`) when it is missing. A golden that exists but
/// cannot be read or parsed panics, so a damaged file never passes as skipped.
pub fn golden_json(path: &Path) -> Option<serde_json::Value> {
    if !path.exists() {
        skipped!("no golden {}", path.display());
        return None;
    }
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    Some(serde_json::from_str(&text).expect("golden json"))
}

/// The golden JSON at `path`, or `None` silently when it cannot be read (the caller says so itself).
pub fn golden_json_silent(path: &Path) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(path).ok()?;
    Some(serde_json::from_str(&text).expect("golden json"))
}

/// The input script a slice can eat, rebuilt from a golden: a `move to` at the position the golden's trace
/// resolved it to, a plain `move`, and `click` / `mouse_down` / `mouse_up`, `key` / `key_down` / `key_up` and
/// `text` as scripted. Any other event type panics.
pub fn slice_script(g: &serde_json::Value) -> serde_json::Value {
    let mut events = Vec::new();
    for e in g["script"].as_array().expect("script") {
        let t = e["t"].as_f64().expect("t");
        match e["type"].as_str().expect("type") {
            "move" if e.get("to").is_some() => {
                let input = g["trace"]
                    .as_array()
                    .expect("trace")
                    .iter()
                    .find(|x| x["kind"] == "input" && x["input"] == "move" && x["t"].as_f64() == Some(t))
                    .expect("the resolved move in the trace");
                events.push(serde_json::json!({ "t": t, "type": "move", "x": input["x"], "y": input["y"] }));
            }
            "move" => events.push(serde_json::json!({ "t": t, "type": "move", "x": e["x"], "y": e["y"] })),
            "click" | "mouse_down" | "mouse_up" => events.push(serde_json::json!({ "t": t, "type": e["type"], "button": e["button"] })),
            "key" | "key_down" | "key_up" => events.push(serde_json::json!({ "t": t, "type": e["type"], "key": e["key"] })),
            "text" => events.push(serde_json::json!({ "t": t, "type": "text", "text": e["text"] })),
            other => panic!("script event {other}"),
        }
    }
    serde_json::json!({ "events": events })
}

/// `reference/maps/multi_bpm.osu`'s metadata as the library lists it.
pub fn library() -> Vec<osu_lazer::song_select::data::SetInfo> {
    use osu_lazer::song_select::data::{DifficultyInfo, OnlineStatus, SetInfo};
    let mut s = SetInfo::new(1, "Ichiban no Takaramono ~Yui final ver.~", "Girls Dead Monster STARRING LiSA", "Yumerios");
    s.status = OnlineStatus::None;
    s.song_source = "Angel Beats!".into();
    s.tags = "Anime pop jpop j-pop ballad My Most Precious Treasure Ending full ver ed version episode ep 10 Japanese Female vocalist sad love song".into();
    s.difficulties = vec![DifficultyInfo { name: "kiai only".into(), star_rating: Some(3.0), circle_size: 3.8, approach_rate: 8.0, overall_difficulty: 6.5, drain_rate: 5.5, length_ms: 60_000.0, bpm: 120.0, ..Default::default() }].into();
    vec![s]
}

/// The three scores the oracle writes into its scratch realm (`UiTreeCommand.addLocalScores`).
pub fn scores() -> Vec<osu_lazer::song_select::details::LeaderboardScore> {
    use osu_lazer::song_select::details::{LeaderboardScore, ScoreId};
    let now: i64 = 1_800_000_000_000;
    let day = 86_400_000.0;
    let one = |rank: &str, name: &str, score: u64, combo: u32, accuracy: f64, mods: &str, age_ms: f64| LeaderboardScore {
        rank: rank.into(),
        name: name.into(),
        score,
        combo,
        accuracy,
        mods: mods.into(),
        id: ScoreId { md5: "revision-a".into(), date_ms: now - age_ms as i64 },
        misses: 0,
        has_replay: false,
    };
    vec![
        one("S", "oracle", 1_234_567, 321, 0.9812, "HDDT", 3.5 * day),
        one("A", "Second Player", 987_654, 280, 0.9423, "", 2.5 * 3_600_000.0),
        one("B", "Third", 654_321, 150, 0.8765, "HDHRDTFL", 200.0 * day),
    ]
}

/// The atlas order is process-wide state of osu-render: every check that renders offscreen holds this lock, so the pixel checks of all
/// modules do not interleave.
static PIXEL_CHECKS: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub fn pixel_lock() -> std::sync::MutexGuard<'static, ()> {
    PIXEL_CHECKS.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// lazer's texture atlases hold their pictures in the order the whole game asked for textures, which a slice cannot know: the oracle's
/// `ORACLE_ATLAS_LOG` (one line per `TextureAtlas.Add`, next to the golden pixels) gives it. Checks that the places osu-render gives the
/// pictures are the places lazer gave them. `None` (after `skipped!`) when the log is missing.
pub fn feed_atlas_order(golden_dir: &Path) -> Option<()> {
    let text = std::fs::read_to_string(golden_dir.join("atlas.jsonl")).ok().or_else(|| {
        skipped!("{} has no atlas.jsonl", golden_dir.display());
        None
    })?;
    let rows: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).expect("atlas log line")).collect();
    for (kind, store) in [("fonts", osu_render::UiStore::Fonts), ("textures", osu_render::UiStore::Textures)] {
        let rows: Vec<&serde_json::Value> = rows.iter().filter(|r| r["store"] == kind && !r["page"].is_null()).collect();
        let entries: Vec<osu_render::UiScriptEntry> = rows
            .iter()
            .map(|r| osu_render::UiScriptEntry { name: r["name"].as_str().expect("name").to_string(), width: r["w"].as_u64().expect("w") as u32, height: r["h"].as_u64().expect("h") as u32 })
            .collect();
        let placed = osu_render::set_ui_atlas_script(store, &entries);
        let mut pages = std::collections::HashMap::new();
        for (r, p) in rows.iter().zip(&placed) {
            let (page, x, y) = p.expect("a picture of lazer's atlas fits a page");
            assert_eq!((x as u64, y as u64), (r["x"].as_u64().expect("x"), r["y"].as_u64().expect("y")), "place of {} in lazer's {kind} atlas", r["name"]);
            // the page numbers differ, but the pictures that shared a page in lazer share one here
            assert_eq!(*pages.entry(r["page"].as_u64().expect("page")).or_insert(page), page, "page of {} in lazer's {kind} atlas", r["name"]);
        }
    }
    Some(())
}

/// Our nodes under `root` that the oracle's `--only-present` keeps (a node that is not present is left out with everything under it), as dump
/// lines parsed: the shape `ui_compare.py tree` reads.
pub fn present_nodes(tree: &osu_ui::Tree, root: osu_ui::NodeId) -> Vec<serde_json::Value> {
    let mut lines = Vec::new();
    osu_ui::dump::dump_node(tree, root, &|id| ("Loaded", tree.node(id).is_alive), &mut lines);
    let mut out = Vec::new();
    let mut skip: Option<String> = None;
    for line in lines {
        let v: serde_json::Value = serde_json::from_str(&line).expect("dump line");
        let path = v["path"].as_str().expect("path").to_string();
        if let Some(s) = &skip {
            if path.starts_with(s.as_str()) {
                continue;
            }
            skip = None;
        }
        if v["present"] != true {
            skip = Some(format!("{path}."));
            continue;
        }
        out.push(v);
    }
    out
}

/// What `ui_compare.py tree A B` says about two lists of snapshots (`{time, gameplay_time, nodes}`) wrapped as dumps: `(passed, report)`.
pub fn compare_trees(py: Py, theirs: Vec<serde_json::Value>, ours: Vec<serde_json::Value>, size: [u32; 2], tag: &str) -> (bool, String) {
    let out = unique_temp_dir(tag, "");
    let wrap = |snaps: Vec<serde_json::Value>, what: &str| serde_json::json!({ "schema": 1, "target": "player", "size": size, "root": what, "snapshots": snaps });
    let (a, b) = (out.join("golden.json"), out.join("ours.json"));
    std::fs::write(&a, wrap(theirs, "oracle").to_string()).unwrap_or_else(|e| panic!("cannot write {}: {e}", a.display()));
    std::fs::write(&b, wrap(ours, "osu-lazer").to_string()).unwrap_or_else(|e| panic!("cannot write {}: {e}", b.display()));
    // Say so here, with the path, if an input is gone before the compare tool reads it: a python traceback
    // (`FileNotFoundError: .../golden.json`) reads like a missing prerequisite but is this check's own race.
    for p in [&a, &b] {
        assert!(p.is_file(), "missing prerequisite: {} (written by this check, gone before ui_compare.py read it)", p.display());
    }
    let o = py.command().arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg("--show").arg("60").arg(&a).arg(&b).output().expect("python runs");
    let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
    let _ = std::fs::remove_dir_all(out);
    (o.status.success(), text)
}
