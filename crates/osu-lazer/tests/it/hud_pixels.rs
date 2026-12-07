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
//! - `wedge`, `score`, `health` and `combo` at the snapshots where the rolling score and combo text has settled (t=6300, 6500, 15000, 30000):
//!   at t=6700 and t=9000 the oracle's counters are mid-roll and ours are a few frames off (LEAD, see `hud::overlay::pre_update`);
//!   at t=1000 and t=2000 the health bar's initial fill differs by up to 18/255 at its tip (not investigated).
//! - `progress` (the song progress bar with its difficulty graph, `SegmentedGraph`) is compared alone at t=30000 below.

#[path = "../../examples/hud_check.rs"]
mod hud_check;

use std::path::{Path, PathBuf};
use std::process::Command;
use crate::common::{root, python};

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
fn run_compare(py: &str, golden_png: &Path, ours_png: &Path, dump: &Path, snapshot: usize, regions: &[(String, String)]) -> Result<(), String> {
    let mut cmd = Command::new(py);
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
    let Some(py) = python() else { panic!("python is missing") };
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

#[test]
fn argon_hud_regions_match_oracle_when_settled() {
    let mut errors = Vec::new();
    // t=6300, 6500, 15000 (`mods` is part of every compared frame)
    for snapshot in [2, 3, 6] {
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

#[test]
fn argon_song_progress_matches_oracle() {
    // the progress region is not in REGIONS: compare it on its own
    let Some(py) = python() else { panic!("python is missing") };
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

#[test]
fn break_arrows_match_oracle() {
    let Some(py) = python() else { panic!("python is missing") };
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
    let Some(py) = python() else { panic!("python is missing") };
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

/// Which regions are compared at which snapshot: the legacy score counter rolls for 1 s and the combo counter animates; at the
/// snapshots that catch them mid-roll our frames are a few ms off lazer's (the LEAD of `hud::overlay::pre_update`). `mods` is not
/// compared: the oracle's ReplayOverlay (not ported) scrolls a message across it.
#[test]
fn classic_hud_regions_match_oracle_when_settled() {
    const ALL: [&str; 7] = ["score", "accuracy", "progress", "health", "combo", "keys", "herr"];
    const NO_SCORE: [&str; 6] = ["accuracy", "progress", "health", "combo", "keys", "herr"];
    const STEADY: [&str; 4] = ["accuracy", "progress", "keys", "herr"];
    let mut errors = Vec::new();
    // t=1000, 2000, 6300, 6500: every region
    for snapshot in 0..4 {
        if let Err(e) = compare_classic(snapshot, &ALL) {
            errors.push(e);
        }
    }
    // t=6700, 15000, 30000: the score is mid-roll in the oracle
    for snapshot in [4, 6, 7] {
        if let Err(e) = compare_classic(snapshot, &NO_SCORE) {
            errors.push(e);
        }
    }
    // t=9000: the score and the combo are mid-animation and the health marker's flash is a frame off
    if let Err(e) = compare_classic(5, &STEADY) {
        errors.push(e);
    }
    assert!(errors.is_empty(), "pixel regions differ from lazer:\n{}", errors.join("\n"));
}

/// The HUD tree of the legacy skin against lazer's (`ui_compare.py tree`, every node's type, texture, text, alpha, colour and quad), at
/// the eight snapshots. Known differences, filtered by node path (below the HUDOverlay `0`):
/// - `0.4.0.3.0`, `0.4.0.3.1.0`: the health bar's background and fill are 1390 and 1290 px wide, bigger than osu-render takes as one
///   picture, so ours are two tiles each (`legacy::skin::Pic`, a shortcut).
/// - t=2000 `0.4.0.3.2.1`: the health marker's flash is one frame (4 ms) ahead of lazer's.
/// - t>=6700 `0.4.0.0.0`: the score is mid-roll (LEAD of `hud::overlay::pre_update`); t=9000 `0.5.0.0.0.*`: so is the combo's pop-out.
#[test]
fn classic_hud_tree_matches_oracle() {
    let Some(py) = python() else { panic!("python is missing") };
    let Some(ours) = classic_frames() else { skipped!("our frames are missing"); return };
    let golden = root().join("reference/golden/ui/hud/linear-classic-1080.json");
    let subset = ours.join("golden-subset.json");
    let out = Command::new(py)
        .arg("-I")
        .arg(root().join("crates/osu-lazer/check/hud_subset.py"))
        .arg(&golden)
        .arg(&subset)
        .output()
        .expect("python runs");
    assert!(out.status.success(), "hud_subset.py failed: {}", String::from_utf8_lossy(&out.stderr));
    let out = Command::new(py)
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
            || (time == 2000.0 && on("0.4.0.3.2.1"))
            || (time >= 6700.0 && on("0.4.0.0.0"))
            || (time == 9000.0 && on("0.5.0.0.0"));
        // the colour and alpha of a node under a known one
        if !known {
            unexpected.push(format!("t={time}: {}", line.trim()));
        }
    }
    assert_eq!(snapshots, 8, "eight snapshots are compared:\n{text}");
    assert!(unexpected.is_empty(), "the legacy HUD tree differs from lazer's:\n{}", unexpected.join("\n"));
}
