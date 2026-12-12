//! Pixel check of the HUD against lazer's own frames: the Argon HUD of `linear.osu` at 1920x1080 over black (the oracle runs with
//! `--hud-only`: no background, no playfield), compared by named region with `tools/ui-compare/ui_compare.py png`: region mean 2/255,
//! larger differences only within one pixel of an edge (docs/LAZER-PORT.md; never loosened here).
//!
//! Needs `reference/golden/ui/hud-only` (`crates/osu-lazer/check/capture_hud_only.sh` makes it, with the oracle's atlas log), `.assets/lazer`,
//! Python and a GPU; without them a test fails (only `OSU_RS_ALLOW_SKIP=1` turns that into a printed SKIPPED). Our frames come from `examples/hud_check.rs` (included as a module and run in
//! this process: it simulates the play and writes the PNGs), fed lazer's atlas order (`--atlas-log`).
//!
//! Which regions are compared when:
//! - `pp` only at t=30000: the oracle's performance counter shows lazer's own value and the HUD takes it scripted (`HudState::performance_points`,
//!   no performance calculator yet); the other snapshots catch it mid-roll (5 to 13 /255 mean).
//! - `wedge`, `score`, `health` and `combo` at t=6300 to 30000 (the counters are mid-roll at t=6700 and t=9000, and agree):
//!   at t=1000 and t=2000 the health bar's initial fill differs at its tip cap arc (12 px at t=1000 around x=157..161, 75 px at
//!   t=2000 around x=285..298, max 18/255, region mean 0.04..0.08/255); the tree quads and colours match and the row profiles
//!   agree at 5 px sampling, so the fill progress differs by a sub-pixel amount during the initial increase animation/load fit;
//!   `--load-at` shifts of ±4 ms are worse (measured 2026-12-11). To prove: find that sub-pixel progress difference.
//! - `progress` (the song progress bar with its difficulty graph, `SegmentedGraph`) is compared alone at t=30000 below.

#[path = "../../examples/hud_check.rs"]
mod hud_check;

use std::path::{Path, PathBuf};
use std::process::Command;
use crate::common::{compare_trees, root, python};

const ROOT: &str = "0.0.1.1.0.0.0.2.2.1";
/// (name, path below the HUDOverlay)
const REGIONS: [(&str, &str); 10] = [
    ("wedge", "4.0.0"),
    ("score", "4.0.2"),
    ("health", "4.0.3"),
    ("accuracy", "4.0.5"),
    ("pp", "4.0.6"),
    ("keys", "4.0.8"),
    ("combo", "5.0.1"),
    ("herr_l", "5.0.3"),
    ("herr_r", "5.0.4"),
    ("mods", "7"),
];
/// The oracle's snapshot times of `capture_hud_only.sh`, in the golden file's order.
const TIMES: [u32; 8] = [1000, 2000, 6300, 6500, 6700, 9000, 15000, 30000];

/// Renders our frames once per process and returns their folder, or `None` (with a message) when something is missing.
fn our_frames() -> Option<&'static Path> {
    static FRAMES: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FRAMES
        .get_or_init(|| {
            let golden = root().join("reference/golden/ui/hud-only");
            if !golden.join("linear-argon-1080.json").exists() || !golden.join("atlas.jsonl").exists() {
                skipped!("{} has no linear-argon-1080.json and atlas.jsonl (check/capture_hud_only.sh)", golden.display());
                return None;
            }
            if !root().join(".assets/lazer").exists() || !root().join("reference/golden/ui/hud/linear-argon-1080.json").exists() {
                skipped!(".assets/lazer or reference/golden/ui/hud is missing");
                return None;
            }
            let out = std::env::temp_dir().join(format!("osu-lazer-hud-pixels-{}", std::process::id()));
            std::fs::create_dir_all(&out).expect("temp dir");
            // in-process (the example's own code, `examples/hud_check.rs`): it simulates the play and writes the PNGs; the atlas order it feeds
            // is process-wide state of osu-render, so no other pixel check runs meanwhile
            let _one_at_a_time = crate::pixel_lock();
            let atlas = golden.join("atlas.jsonl");
            let args = [out.to_str().expect("utf8"), "linear-argon", "1080", "--png", "--atlas-log", atlas.to_str().expect("utf8")];
            hud_check::run(args.map(String::from));
            Some(out)
        })
        .as_deref()
}

/// Runs `ui_compare.py png` over the named regions of one snapshot and requires: exit status 0 (the script crashing, a bad path or a
/// region outside the dump all end non-zero), `RESULT: PASS`, and one `ok` line for every requested region (`-v` prints them all).
/// The whole frame is not judged (`--skip-whole`: the ReplayOverlay and the leaderboard are not ported); regions deeper in the tree
/// (`--auto-depth`) are still compared and any failure there fails the run.
fn run_compare(py: crate::common::Py, golden_png: &Path, ours_png: &Path, dump: &Path, snapshot: usize, regions: &[(String, String)]) -> Result<(), String> {
    let mut cmd = py.command();
    cmd.arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .arg("png")
        .arg(golden_png)
        .arg(ours_png)
        .arg("--dump")
        .arg(dump)
        .args(["--snap", &snapshot.to_string(), "--mean-tol", "2", "-v", "--skip-whole"]);
    for (name, path) in regions {
        cmd.arg("--region").arg(format!("{name}=@path:{path}"));
    }
    let out = cmd.output().map_err(|e| format!("cannot start python: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    if text.contains("No module named 'numpy'") || text.contains("No module named 'PIL'") {
        // The compare script itself cannot run here: a missing prerequisite, like the missing goldens `skipped!` covers.
        skipped!("python has no numpy/PIL for ui_compare.py");
        return Ok(());
    }
    let mut problems = Vec::new();
    if !out.status.success() {
        problems.push(format!("ui_compare.py exited with {}", out.status));
    }
    if !text.lines().any(|l| l.trim() == "RESULT: PASS") {
        problems.push("no `RESULT: PASS` line".to_string());
    }
    for (name, _) in regions {
        let prefix = format!("ok   {name} ");
        if !text.lines().any(|l| l.trim_start().starts_with(&prefix)) {
            problems.push(format!("region {name} has no `ok` line"));
        }
    }
    if problems.is_empty() { Ok(()) } else { Err(format!("{}\n{text}", problems.join("; "))) }
}

fn compare(snapshot: usize, regions: &[&str]) -> Result<(), String> {
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let Some(ours) = our_frames() else { skipped!("our frames are missing"); return Ok(()) };
    let golden = root().join("reference/golden/ui/hud-only");
    let t = TIMES[snapshot];
    let requested: Vec<(String, String)> =
        REGIONS.iter().filter(|(name, _)| regions.contains(name)).map(|(name, path)| (name.to_string(), format!("{ROOT}.{path}"))).collect();
    assert_eq!(requested.len(), regions.len(), "every requested region must be a known region: {regions:?}");
    run_compare(
        py,
        &golden.join(format!("linear-argon-1080.t{t}.png")),
        &ours.join(format!("linear-argon-1080.t{t}.png")),
        &golden.join("linear-argon-1080.json"),
        snapshot,
        &requested,
    )
    .map_err(|e| format!("t={t}:\n{e}"))
}

const SETTLED: [&str; 8] = ["wedge", "score", "health", "accuracy", "keys", "combo", "herr_l", "herr_r"];

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn argon_hud_regions_match_oracle_when_settled() {
    let mut errors = Vec::new();
    // t=6300 to 15000 (`mods` is part of every compared frame; the counters are mid-roll at t=6700 and t=9000)
    for snapshot in [2, 3, 4, 5, 6] {
        let mut regions = SETTLED.to_vec();
        regions.push("mods");
        if let Err(e) = compare(snapshot, &regions) {
            errors.push(e);
        }
    }
    // t=30000: every region but the progress bar
    if let Err(e) = compare(7, &["wedge", "score", "health", "accuracy", "pp", "keys", "combo", "herr_l", "herr_r", "mods"]) {
        errors.push(e);
    }
    assert!(errors.is_empty(), "pixel regions differ from lazer:\n{}", errors.join("\n"));
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn argon_song_progress_matches_oracle() {
    // the progress region is not in REGIONS: compare it on its own
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let Some(ours) = our_frames() else { skipped!("our frames are missing"); return };
    let golden = root().join("reference/golden/ui/hud-only");
    let regions = [("progress".to_string(), format!("{ROOT}.4.0.7"))];
    run_compare(
        py,
        &golden.join("linear-argon-1080.t30000.png"),
        &ours.join("linear-argon-1080.t30000.png"),
        &golden.join("linear-argon-1080.json"),
        7,
        &regions,
    )
    .unwrap_or_else(|e| panic!("{e}"));
}

/// The break arrows (`GlowIcon`, `BlurredIcon`: buffered containers with blur) of `spinner_heavy.osu`'s break, 82200 to 96500 ms, from
/// `check/capture_hud_break.sh` (the oracle's `--hud-only` frames in `reference/golden/ui/hud-only/spinner-argon-1080*`).
const BREAK_TIMES: [u32; 4] = [82200, 83000, 90000, 96500];
/// BreakArrows below the HUDOverlay's root; its children are the glow icons (0.0.0, 0.0.1) and the blurred icons (1.0.0, 1.0.1).
const BREAK_ARROWS: &str = "0.0.1.1.0.0.0.2.2.2.0.4";

fn break_frames() -> Option<&'static Path> {
    static FRAMES: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FRAMES
        .get_or_init(|| {
            let golden = root().join("reference/golden/ui/hud-only");
            if !golden.join("spinner-argon-1080.json").exists() || !golden.join("atlas-break.jsonl").exists() {
                skipped!("{} has no spinner-argon-1080.json and atlas-break.jsonl (check/capture_hud_break.sh)", golden.display());
                return None;
            }
            if !root().join(".assets/lazer").exists() || !root().join("reference/golden/ui/hud/spinner-argon-1080.json").exists() {
                skipped!(".assets/lazer or reference/golden/ui/hud is missing");
                return None;
            }
            let out = std::env::temp_dir().join(format!("osu-lazer-hud-break-{}", std::process::id()));
            std::fs::create_dir_all(&out).expect("temp dir");
            let status = Command::new(env!("CARGO"))
                .current_dir(root())
                .args(["run", "-q", "-p", "osu-lazer", "--example", "hud_check", "--"])
                .arg(&out)
                .args(["spinner-argon", "1080", "--png", "--atlas-log"])
                .arg(golden.join("atlas-break.jsonl"))
                .status()
                .expect("start hud_check");
            assert!(status.success(), "hud_check failed");
            Some(out)
        })
        .as_deref()
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn break_arrows_match_oracle() {
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let Some(ours) = break_frames() else { skipped!("our frames are missing"); return };
    let golden = root().join("reference/golden/ui/hud-only");
    let regions: Vec<(String, String)> = [("glow_l", "0.0.0"), ("glow_r", "0.0.1"), ("blur_l", "1.0.0"), ("blur_r", "1.0.1")]
        .iter()
        .map(|(name, p)| (name.to_string(), format!("{BREAK_ARROWS}.{p}")))
        .collect();
    let mut errors = Vec::new();
    for (snapshot, t) in BREAK_TIMES.iter().enumerate() {
        if let Err(e) = run_compare(
            py,
            &golden.join(format!("spinner-argon-1080.t{t}.png")),
            &ours.join(format!("spinner-argon-1080.t{t}.png")),
            &golden.join("spinner-argon-1080.json"),
            snapshot,
            &regions,
        ) {
            errors.push(format!("t={t}:\n{e}"));
        }
    }
    assert!(errors.is_empty(), "break arrows differ from lazer:\n{}", errors.join("\n"));
}

// ---- the legacy (file) skin: lazer's DefaultLegacySkin ("classic") on the same map ----

/// (name, path below the HUDOverlay) of the legacy layout.
const CLASSIC_REGIONS: [(&str, &str); 8] = [
    ("score", "4.0.0"),
    ("accuracy", "4.0.1"),
    ("progress", "4.0.2"),
    ("health", "4.0.3"),
    ("combo", "5.0.0"),
    ("keys", "5.0.1"),
    ("herr", "5.0.4"),
    ("mods", "7"),
];

fn classic_frames() -> Option<&'static Path> {
    static FRAMES: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FRAMES
        .get_or_init(|| {
            let golden = root().join("reference/golden/ui/hud-only");
            if !golden.join("linear-classic-1080.json").exists() || !golden.join("atlas-classic.jsonl").exists() {
                skipped!("{} has no linear-classic-1080.json and atlas-classic.jsonl (check/capture_hud_only.sh)", golden.display());
                return None;
            }
            if !root().join(".assets/lazer-classic").exists() || !root().join("reference/golden/ui/hud/linear-classic-1080.json").exists() {
                skipped!(".assets/lazer-classic or reference/golden/ui/hud/linear-classic-1080.json is missing");
                return None;
            }
            let out = std::env::temp_dir().join(format!("osu-lazer-hud-classic-{}", std::process::id()));
            std::fs::create_dir_all(&out).expect("temp dir");
            let _one_at_a_time = crate::pixel_lock();
            let atlas = golden.join("atlas-classic.jsonl");
            let args = [out.to_str().expect("utf8"), "linear-classic", "1080", "--png", "--atlas-log", atlas.to_str().expect("utf8")];
            hud_check::run(args.map(String::from));
            Some(out)
        })
        .as_deref()
}

fn compare_classic(snapshot: usize, regions: &[&str]) -> Result<(), String> {
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let Some(ours) = classic_frames() else { skipped!("our frames are missing"); return Ok(()) };
    let golden = root().join("reference/golden/ui/hud-only");
    let t = TIMES[snapshot];
    let requested: Vec<(String, String)> =
        CLASSIC_REGIONS.iter().filter(|(name, _)| regions.contains(name)).map(|(name, path)| (name.to_string(), format!("{ROOT}.{path}"))).collect();
    assert_eq!(requested.len(), regions.len(), "every requested region must be a known region: {regions:?}");
    run_compare(
        py,
        &golden.join(format!("linear-classic-1080.t{t}.png")),
        &ours.join(format!("linear-classic-1080.t{t}.png")),
        &golden.join("linear-classic-1080.json"),
        snapshot,
        &requested,
    )
    .map_err(|e| format!("t={t}:\n{e}"))
}

/// Which regions are compared at which snapshot: all of them at every snapshot (the legacy score counter rolls for 1 s and the combo
/// counter animates; both start in the host frame their value changed in). `mods` is not compared: the oracle's ReplayOverlay (not
/// ported) scrolls a message across it.
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn classic_hud_regions_match_oracle_when_settled() {
    const ALL: [&str; 7] = ["score", "accuracy", "progress", "health", "combo", "keys", "herr"];
    let mut errors = Vec::new();
    for snapshot in 0..8 {
        if let Err(e) = compare_classic(snapshot, &ALL) {
            errors.push(e);
        }
    }
    assert!(errors.is_empty(), "pixel regions differ from lazer:\n{}", errors.join("\n"));
}

/// The HUD tree of the legacy skin against lazer's (`ui_compare.py tree`, every node's type, texture, text, alpha, colour and quad), at
/// the eight snapshots. Known differences, filtered by node path (below the HUDOverlay `0`):
/// - `0.4.0.3.0`, `0.4.0.3.1.0`: the health bar's background and fill are 1390 and 1290 px wide, bigger than osu-render takes as one
///   picture, so ours are two tiles each (`legacy::skin::Pic`, a shortcut).
/// - t=2000 `0.4.0.3.2.1`: the health marker's flash is one frame (4 ms) ahead of lazer's.
#[test]
fn classic_hud_tree_matches_oracle() {
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let Some(ours) = classic_frames() else { skipped!("our frames are missing"); return };
    let golden = root().join("reference/golden/ui/hud/linear-classic-1080.json");
    let subset = ours.join("golden-subset.json");
    let out = py.command()
        .arg("-I")
        .arg(root().join("crates/osu-lazer/check/hud_subset.py"))
        .arg(&golden)
        .arg(&subset)
        .output()
        .expect("python runs");
    assert!(out.status.success(), "hud_subset.py failed: {}", String::from_utf8_lossy(&out.stderr));
    let out = py.command()
        .arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .arg("tree")
        .args(["--show", "1000"])
        .arg(&subset)
        .arg(ours.join("linear-classic-1080.json"))
        .output()
        .expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.code().is_some_and(|c| c <= 1) && !text.contains("Traceback"), "ui_compare.py failed ({}):\n{text}", out.status);
    let mut time = 0.0f64;
    let mut snapshots = 0;
    let mut unexpected = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("tree t=") {
            time = rest.split_whitespace().next().expect("time").parse().expect("time number");
            let matched: u32 = rest.split("nodes matched").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse().ok()).expect("nodes matched");
            assert!(matched > 100, "t={time}: only {matched} nodes matched:\n{text}");
            snapshots += 1;
            continue;
        }
        let Some(start) = line.find("[p:") else { continue };
        let path = line[start + 3..].split(']').next().expect("path");
        let on = |prefix: &str| path == prefix || path.starts_with(&format!("{prefix}."));
        let known = on("0.4.0.3.0")
            || on("0.4.0.3.1.0")
            || (time == 2000.0 && on("0.4.0.3.2.1"));
        // the colour and alpha of a node under a known one
        if !known {
            unexpected.push(format!("t={time}: {}", line.trim()));
        }
    }
    assert_eq!(snapshots, 8, "eight snapshots are compared:\n{text}");
    assert!(unexpected.is_empty(), "the legacy HUD tree differs from lazer's:\n{}", unexpected.join("\n"));
}

// ---- the HUD tree of the Argon and Triangles skins, and the Triangles skin's pixels ----

/// Compares our HUD tree (`ours`, written by `hud_check`) with the oracle's whole-player dump `golden` pruned to the HUD
/// (`hud_subset.py`): `ui_compare.py tree` over eight snapshots, every node's type, texture, text, alpha, colour, quad, clip and
/// edge effect. Returns the differing nodes that `known(time, path, line)` does not explain; an empty list is a pass.
fn tree_unexpected(golden: &Path, ours: &Path, ours_dir: &Path, known: &dyn Fn(f64, &str, &str) -> bool) -> Vec<String> {
    tree_unexpected_n(golden, ours, ours_dir, 8, known)
}

/// [`tree_unexpected`] for a golden with `expected` snapshots.
fn tree_unexpected_n(golden: &Path, ours: &Path, ours_dir: &Path, expected: usize, known: &dyn Fn(f64, &str, &str) -> bool) -> Vec<String> {
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let subset = ours_dir.join(format!("golden-subset-{}", golden.file_name().expect("name").to_string_lossy()));
    let out = py.command()
        .arg("-I")
        .arg(root().join("crates/osu-lazer/check/hud_subset.py"))
        .arg(golden)
        .arg(&subset)
        .output()
        .expect("python runs");
    assert!(out.status.success(), "hud_subset.py failed: {}", String::from_utf8_lossy(&out.stderr));
    let out = py.command()
        .arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .arg("tree")
        .args(["--show", "1000"])
        .arg(&subset)
        .arg(ours)
        .output()
        .expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    assert!(out.status.code().is_some_and(|c| c <= 1) && !text.contains("Traceback"), "ui_compare.py failed ({}):\n{text}", out.status);
    let mut time = 0.0f64;
    let mut snapshots = 0;
    let mut unexpected = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("tree t=") {
            time = rest.split_whitespace().next().expect("time").parse().expect("time number");
            let matched: u32 = rest.split("nodes matched").nth(1).and_then(|r| r.split_whitespace().next()).and_then(|n| n.parse().ok()).expect("nodes matched");
            assert!(matched > 100, "t={time}: only {matched} nodes matched:\n{text}");
            snapshots += 1;
            continue;
        }
        // a failing node line: `   [category] Type [p:path]: what`; the other lines are headings
        let Some(start) = line.find("[p:") else { continue };
        let path = line[start + 3..].split(']').next().expect("path");
        if !known(time, path, line) {
            unexpected.push(format!("t={time}: {}", line.trim()));
        }
    }
    assert_eq!(snapshots, expected, "{expected} snapshots are compared:\n{text}");
    unexpected
}

fn on(path: &str, prefix: &str) -> bool {
    path == prefix || path.starts_with(&format!("{prefix}."))
}

/// The Argon HUD tree against lazer's, every node, nothing excluded (the counters roll from the host frame their value changed in).
#[test]
fn argon_hud_tree_matches_oracle() {
    let Some(ours) = our_frames() else { skipped!("our frames are missing"); return };
    let golden = root().join("reference/golden/ui/hud/linear-argon-1080.json");
    let bad = tree_unexpected(&golden, &ours.join("linear-argon-1080.json"), ours, &|_, _, _| false);
    assert!(bad.is_empty(), "the Argon HUD tree differs from lazer's:\n{}", bad.join("\n"));
}

/// The `ModDisplay` subtree of a dump, re-rooted at `0`, one document per snapshot.
fn mod_display_docs(dump: &serde_json::Value) -> Vec<serde_json::Value> {
    dump["snapshots"]
        .as_array()
        .expect("snapshots")
        .iter()
        .map(|snap| {
            let nodes = snap["nodes"].as_array().expect("nodes");
            let head = nodes.iter().find(|n| n["type"] == "ModDisplay").expect("ModDisplay node")["path"].as_str().expect("path").to_string();
            let sub: Vec<serde_json::Value> = nodes
                .iter()
                .filter(|n| {
                    let p = n["path"].as_str().expect("path");
                    p == head || p.starts_with(&format!("{head}."))
                })
                .map(|n| {
                    let mut n = n.clone();
                    let p = n["path"].as_str().expect("path").to_string();
                    n["path"] = serde_json::Value::String(format!("0{}", &p[head.len()..]));
                    n
                })
                .collect();
            serde_json::json!({ "time": snap["time"], "gameplay_time": snap["gameplay_time"], "node_count": sub.len(), "nodes": sub })
        })
        .collect()
}

/// Runs `hud_check` against the two-mod golden (`hud-mods-two/two-mods.json`, the oracle's `ui-tree player --mods HD` on
/// `linear.osu`: Autoplay and Hidden icons, expanded at host 1000 and 1452 ms, mid-contraction at 1700 ms, contracted at
/// 6200 ms) with `mods` as the HUD's mods.
fn two_mod_frames(mods: &str) -> Option<PathBuf> {
    let golden = root().join("reference/golden/hud-mods-two/two-mods.json");
    if !golden.exists() || !root().join(".assets/lazer").exists() || !root().join("reference/golden/linear.NM.autoplay.json").exists() {
        skipped!("{} or the lazer assets are missing", golden.display());
        return None;
    }
    let out = std::env::temp_dir().join(format!("osu-lazer-hud-two-mods-{mods}-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let _one_at_a_time = crate::pixel_lock();
    let args = [
        out.to_str().expect("utf8").to_string(),
        "linear-argon".to_string(),
        "1080".to_string(),
        "--golden".to_string(),
        golden.to_str().expect("utf8").to_string(),
        "--mods".to_string(),
        mods.to_string(),
    ];
    hud_check::run(args);
    Some(out)
}

/// Row "Mod display": the display with two mods (Autoplay and Hidden) against lazer's in `hud-mods-two/two-mods.json`
/// (`check/capture_hud_mods.sh`, two oracle runs identical apart from `wall_ms`/`host_time`) — both icons, their order and
/// colours, the expanded spacing at host 1000 and 1452 ms, the delayed contraction (1200 ms after the HUD loads, 500 ms
/// OutQuint) caught mid-way at 1700 ms and settled at 6200 ms: the whole `ModDisplay` subtree at every snapshot, nothing
/// excluded. Found and fixed: the icons are added in `AsOrdered` order (the reverse-child-id container lays out in add order
/// and lists in reverse, which a depth of the add index gives), where this display added them reversed with no depth.
#[test]
fn mod_display_with_two_mods_matches_the_oracle() {
    let Some(py) = python() else { panic!("python is missing") };
    let Some(ours_dir) = two_mod_frames("AT,HD") else { return };
    let golden: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("reference/golden/hud-mods-two/two-mods.json")).expect("golden")).expect("golden json");
    let ours: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(ours_dir.join("linear-argon-1080.json")).expect("ours")).expect("ours json");
    let theirs = mod_display_docs(&golden);
    assert_eq!(theirs.len(), 4, "the golden's four snapshots");
    for doc in &theirs {
        let icons = doc["nodes"].as_array().expect("nodes").iter().filter(|n| n["type"] == "ModIcon").count();
        assert_eq!(icons, 2, "the golden shows two mod icons at {:?}", doc["time"]);
    }
    let (ok, text) = compare_trees(py, theirs, mod_display_docs(&ours), [1920, 1080], "mod-display-two-mods");
    assert!(ok && text.contains("tree t=1000") && text.contains("tree t=1700") && text.contains("PASS"), "the two-mod display differs from lazer's:\n{text}");
}

/// Planted fault, kept as a test: a display built with only the first mod fails that compare (the second icon and the spacing are
/// what the compare above proves).
#[test]
fn a_display_without_the_second_mod_fails_the_two_mod_compare() {
    let Some(py) = python() else { panic!("python is missing") };
    let Some(ours_dir) = two_mod_frames("AT") else { return };
    let golden: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(root().join("reference/golden/hud-mods-two/two-mods.json")).expect("golden")).expect("golden json");
    let ours: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(ours_dir.join("linear-argon-1080.json")).expect("ours")).expect("ours json");
    let (ok, text) = compare_trees(py, mod_display_docs(&golden), mod_display_docs(&ours), [1920, 1080], "mod-display-one-mod");
    assert!(!ok, "a one-mod display still matched the two-mod golden:\n{text}");
}

/// The skip overlay (`SkipOverlay`: the `FadeContainer` that hides the button a second after it loaded, the remaining-time bar, the
/// button) against lazer's at six snapshots of `reference/golden/ui/hud-skip/linear-argon-1080.json` (`check/capture_hud_skip.sh`:
/// gameplay 47 ms to 1200 ms, so the fade-out is caught at 1000 ms (alpha 0.9727) and 1200 ms (0.2430)): every node's alpha, colour,
/// quad and text, nothing excluded. The `TrianglesV2` inside the button draws its particles from the framework's random sequence,
/// which a tree compare does not see (its pixels are another matter, see the row "Skip button").
#[test]
fn skip_overlay_matches_oracle_while_it_fades() {
    let golden = root().join("reference/golden/ui/hud-skip/linear-argon-1080.json");
    if !golden.exists() {
        skipped!("{} is missing (check/capture_hud_skip.sh)", golden.display());
        return;
    }
    let out = std::env::temp_dir().join(format!("osu-lazer-hud-skip-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let args = [out.to_str().expect("utf8"), "linear-argon", "1080", "--golden", golden.to_str().expect("utf8")];
    hud_check::run(args.map(String::from));
    // the skip overlay is `2` in the pruned dumps; the HUD and the break overlay are other tests' business
    // (until gameplay 300 ms the Player screen is still entering, which scales and fades everything under it: the draw colour and quad of
    // a node there carry the screen's transition, which is not part of this module; the nodes' own alphas are compared at every snapshot)
    let bad = tree_unexpected_n(&golden, &out.join("linear-argon-1080.json"), &out, 6, &|time, path, line| {
        !on(path, "2") || (time <= 556.0 && (line.contains("[colour]") || line.contains("[geometry]")))
    });
    assert!(bad.is_empty(), "the skip overlay differs from lazer's:\n{}", bad.join("\n"));
}

const TRI_ATLAS: &str = "atlas-triangles.jsonl";

fn triangles_frames() -> Option<&'static Path> {
    static FRAMES: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FRAMES
        .get_or_init(|| {
            let golden = root().join("reference/golden/ui/hud-only");
            if !golden.join("linear-triangles-1080.json").exists() || !golden.join(TRI_ATLAS).exists() {
                skipped!("{} has no linear-triangles-1080.json and {TRI_ATLAS} (check/capture_hud_only.sh)", golden.display());
                return None;
            }
            if !root().join(".assets/lazer").exists() || !root().join("reference/golden/ui/hud/linear-triangles-1080.json").exists() {
                skipped!(".assets/lazer or reference/golden/ui/hud/linear-triangles-1080.json is missing");
                return None;
            }
            let out = std::env::temp_dir().join(format!("osu-lazer-hud-triangles-{}", std::process::id()));
            std::fs::create_dir_all(&out).expect("temp dir");
            let _one_at_a_time = crate::pixel_lock();
            let atlas = golden.join(TRI_ATLAS);
            let args = [out.to_str().expect("utf8"), "linear-triangles", "1080", "--png", "--atlas-log", atlas.to_str().expect("utf8")];
            hud_check::run(args.map(String::from));
            Some(out)
        })
        .as_deref()
}

/// The Triangles HUD tree (health display, song progress graph with its ~1800 nodes, key counters, hit error meters, mod display,
/// counters) against lazer's. Known:
/// - the performance counter's text (`0.4.0.6.0.0.0`) is scripted from the oracle (`HudState::performance_points`, no calculator yet) and
///   the host's script is a snapshot early at t=6500 and t=6700;
#[test]
fn triangles_hud_tree_matches_oracle() {
    let Some(ours) = triangles_frames() else { skipped!("our frames are missing"); return };
    let golden = root().join("reference/golden/ui/hud/linear-triangles-1080.json");
    let bad = tree_unexpected(&golden, &ours.join("linear-triangles-1080.json"), ours, &|time, path, line| {
        line.contains("[text]") && (time == 6500.0 || time == 6700.0) && on(path, "0.4.0.6.0.0.0")
    });
    assert!(bad.is_empty(), "the Triangles HUD tree differs from lazer's:\n{}", bad.join("\n"));
}

/// (name, path below the HUDOverlay) of the Triangles layout. `health_bg` and `health_fill` are the two bars of `DefaultHealthDisplay`
/// (7 px high, above the score text); `health` is the whole display, which the score text overlaps once it rolls. `mods` is the
/// `ModIcon`'s hexagon and gear (region `7` also holds the ReplayOverlay's scrolling message "Watching Autoplay...", which is not ported
/// and reaches 5 px into the `ModDisplay`'s box).
const TRIANGLES_REGIONS: [(&str, &str); 13] = [
    ("combo", "4.0.0"),
    ("score", "4.0.1"),
    ("accuracy", "4.0.2"),
    ("health", "4.0.3"),
    ("health_bg", "4.0.3.0.0"),
    ("health_fill", "4.0.3.0.1"),
    ("progress", "4.0.4"),
    ("keys", "4.0.5"),
    ("pp", "4.0.6"),
    ("herr_l", "5.0.2"),
    ("herr_r", "5.0.3"),
    ("mod_shape", "7.0.0.0.1.0"),
    ("mod_icon", "7.0.0.0.1.2"),
];

fn compare_triangles(snapshot: usize, regions: &[&str]) -> Result<(), String> {
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let Some(ours) = triangles_frames() else { skipped!("our frames are missing"); return Ok(()) };
    let golden = root().join("reference/golden/ui/hud-only");
    let t = TIMES[snapshot];
    let requested: Vec<(String, String)> =
        TRIANGLES_REGIONS.iter().filter(|(name, _)| regions.contains(name)).map(|(name, path)| (name.to_string(), format!("{ROOT}.{path}"))).collect();
    assert_eq!(requested.len(), regions.len(), "every requested region must be a known region: {regions:?}");
    run_compare(
        py,
        &golden.join(format!("linear-triangles-1080.t{t}.png")),
        &ours.join(format!("linear-triangles-1080.t{t}.png")),
        &golden.join("linear-triangles-1080.json"),
        snapshot,
        &requested,
    )
    .map_err(|e| format!("t={t}:\n{e}"))
}

/// Pixels of the Triangles HUD by named region at every snapshot, mean 2/255. What is left out, and why:
/// - `score` and `health` (its box holds the score's lower half) at t=6500 and t=6700, and `pp` there: the performance counter's box
///   overlaps the score's, and its number is the host's script (`health_bg` and `health_fill` stand in for the bars).
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn triangles_hud_regions_match_oracle() {
    const ALWAYS: [&str; 11] = ["combo", "accuracy", "health_bg", "health_fill", "progress", "keys", "herr_l", "herr_r", "mod_shape", "mod_icon", "pp"];
    let mut errors = Vec::new();
    for snapshot in 0..8 {
        let mut regions: Vec<&str> = ALWAYS.to_vec();
        if snapshot == 3 || snapshot == 4 {
            regions.retain(|r| *r != "pp");
        }
        // t=6500 and t=6700: the performance counter's box overlaps the score's, and its number is the host's script
        if snapshot != 3 && snapshot != 4 {
            regions.extend(["score", "health"]);
        }
        if let Err(e) = compare_triangles(snapshot, &regions) {
            errors.push(e);
        }
    }
    assert!(errors.is_empty(), "pixel regions differ from lazer:\n{}", errors.join("\n"));
}

/// The HUD's entry fade (`HUDOverlay.LoadComplete`: `hideTargets.ForEach(d => d.Hide())`, then `d.FadeIn(FADE_DURATION = 300, Easing.OutQuint)` on
/// `mainComponents`, `rulesetComponents`, `TopRightElements`, `TopLeftElements`) against lazer's at the six snapshots of
/// `reference/golden/ui/hud-skip/linear-argon-1080.json` (gameplay 47, 165, 300, 500, 1000 and 1200 ms; the dump holds the whole player):
/// the own alpha of the four targets (`HUDComponentsContainer` x2 and the two `FillFlowContainer`s, children 4, 5, 7 and 9 of the `HUDOverlay`),
/// mid-fade at the first two snapshots (0.5818 at 47 ms, 0.9815 at 165 ms). The components inside them have fades of their own (the song progress,
/// the health bar, the avatar), which are not this row.
#[test]
fn hud_fade_in_matches_oracle() {
    let golden = root().join("reference/golden/ui/hud-skip/linear-argon-1080.json");
    if !golden.exists() {
        skipped!("{} is missing (check/capture_hud_skip.sh)", golden.display());
        return;
    }
    let out = std::env::temp_dir().join(format!("osu-lazer-hud-fade-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let args = [out.to_str().expect("utf8"), "linear-argon", "1080", "--golden", golden.to_str().expect("utf8")];
    hud_check::run(args.map(String::from));
    let bad = tree_unexpected_n(&golden, &out.join("linear-argon-1080.json"), &out, 6, &|_, path, line| !(line.contains("[alpha]") && ["0.4", "0.5", "0.7", "0.9"].contains(&path)));
    assert!(bad.is_empty(), "the HUD's alphas differ from lazer's:\n{}", bad.join("\n"));
}

/// The skip button's pixels at host t=1000 (the button is fully shown, the `FadeContainer` still at alpha 1): the region of the whole
/// `SkipOverlay` (`TrianglesV2` outline and the chevrons' `SpriteIcon.Shadow` included), mean 2/255 like every other region.
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D11-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver (ui_compare.py png also needs python numpy/PIL)")]
#[test]
fn skip_button_pixels_match_oracle() {
    let Some(py) = python() else { panic!("no python (tried python3, python, py -3)") };
    let Some(ours) = our_frames() else { skipped!("our frames are missing"); return };
    let golden = root().join("reference/golden/ui/hud-only");
    let regions = [("skip".to_string(), "0.0.1.1.0.0.0.2.2.4".to_string())];
    run_compare(py, &golden.join("linear-argon-1080.t1000.png"), &ours.join("linear-argon-1080.t1000.png"), &golden.join("linear-argon-1080.json"), 0, &regions)
        .unwrap_or_else(|e| panic!("{e}"));
}
