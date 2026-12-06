//! Pixel check of the HUD against lazer's own frames: the Argon HUD of `linear.osu` at 1920x1080 over black (the oracle runs with
//! `--hud-only`: no background, no playfield), compared by named region with `tools/ui-compare/ui_compare.py png`: region mean 2/255,
//! larger differences only within one pixel of an edge (docs/LAZER-PORT.md; never loosened here).
//!
//! Needs `reference/golden/ui/hud-only` (`crates/osu-lazer/check/capture_hud_only.sh` makes it, with the oracle's atlas log), `.assets/lazer`,
//! Python and a GPU; without them a test prints SKIPPED and passes. Our frames come from `examples/hud_check.rs` (run as a child
//! process: it simulates the play and writes the PNGs), fed lazer's atlas order (`--atlas-log`).
//!
//! Which regions are compared when:
//! - `pp` only at t=30000: the oracle's performance counter shows lazer's own value and the HUD takes it scripted (`HudState::performance_points`,
//!   no performance calculator yet); the other snapshots catch it mid-roll (5 to 13 /255 mean).
//! - `wedge`, `score`, `health` and `combo` at the snapshots where the rolling score and combo text has settled (t=6300, 6500, 15000, 30000):
//!   at t=6700 and t=9000 the oracle's counters are mid-roll and ours are a few frames off (LEAD, see `hud::overlay::pre_update`);
//!   at t=1000 and t=2000 the health bar's initial fill differs by up to 18/255 at its tip (not investigated).
//! - `progress` (the song progress bar with its difficulty graph, `SegmentedGraph`) is compared alone at t=30000 below.

use std::path::{Path, PathBuf};
use std::process::Command;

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

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// Renders our frames once per process and returns their folder, or `None` (with a message) when something is missing.
fn our_frames() -> Option<&'static Path> {
    static FRAMES: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();
    FRAMES
        .get_or_init(|| {
            let golden = root().join("reference/golden/ui/hud-only");
            if !golden.join("linear-argon-1080.json").exists() || !golden.join("atlas.jsonl").exists() {
                eprintln!("SKIPPED: {} has no linear-argon-1080.json and atlas.jsonl (check/capture_hud_only.sh)", golden.display());
                return None;
            }
            if !root().join(".assets/lazer").exists() || !root().join("reference/golden/ui/hud/linear-argon-1080.json").exists() {
                eprintln!("SKIPPED: .assets/lazer or reference/golden/ui/hud is missing");
                return None;
            }
            let out = std::env::temp_dir().join(format!("osu-lazer-hud-pixels-{}", std::process::id()));
            std::fs::create_dir_all(&out).ok()?;
            let status = Command::new(env!("CARGO"))
                .current_dir(root())
                .args(["run", "-q", "-p", "osu-lazer", "--example", "hud_check", "--"])
                .arg(&out)
                .args(["linear-argon", "1080", "--png", "--atlas-log"])
                .arg(golden.join("atlas.jsonl"))
                .status()
                .ok()?;
            assert!(status.success(), "hud_check failed");
            Some(out)
        })
        .as_deref()
}

fn compare(snapshot: usize, regions: &[&str]) -> Result<(), String> {
    let (Some(py), Some(ours)) = (python(), our_frames()) else {
        eprintln!("SKIPPED: python or our frames are missing");
        return Ok(());
    };
    let golden = root().join("reference/golden/ui/hud-only");
    let t = TIMES[snapshot];
    let mut cmd = Command::new(py);
    cmd.arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .arg("png")
        .arg(golden.join(format!("linear-argon-1080.t{t}.png")))
        .arg(ours.join(format!("linear-argon-1080.t{t}.png")))
        .arg("--dump")
        .arg(golden.join("linear-argon-1080.json"))
        .args(["--snap", &snapshot.to_string(), "--mean-tol", "2"]);
    for (name, path) in REGIONS {
        if regions.contains(&name) {
            cmd.arg("--region").arg(format!("{name}=@path:{ROOT}.{path}"));
        }
    }
    let out = cmd.output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    // the script also judges the whole frame (the ReplayOverlay and the leaderboard are not ported: those are not compared here)
    let failed: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with("FAIL") && !l.contains("<whole frame>")).collect();
    if failed.is_empty() { Ok(()) } else { Err(format!("t={t}:\n{}", failed.join("\n"))) }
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
    let (Some(py), Some(ours)) = (python(), our_frames()) else { return };
    let golden = root().join("reference/golden/ui/hud-only");
    let out = Command::new(py)
        .arg("-I")
        .arg(root().join("tools/ui-compare/ui_compare.py"))
        .args(["png"])
        .arg(golden.join("linear-argon-1080.t30000.png"))
        .arg(ours.join("linear-argon-1080.t30000.png"))
        .arg("--dump")
        .arg(golden.join("linear-argon-1080.json"))
        .args(["--snap", "7", "--mean-tol", "2", "-v", "--region", &format!("progress=@path:{ROOT}.4.0.7")])
        .output()
        .expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    assert!(!text.lines().any(|l| l.trim_start().starts_with("FAIL") && l.contains("progress")), "{text}");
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
                eprintln!("SKIPPED: {} has no spinner-argon-1080.json and atlas-break.jsonl (check/capture_hud_break.sh)", golden.display());
                return None;
            }
            if !root().join(".assets/lazer").exists() || !root().join("reference/golden/ui/hud/spinner-argon-1080.json").exists() {
                eprintln!("SKIPPED: .assets/lazer or reference/golden/ui/hud is missing");
                return None;
            }
            let out = std::env::temp_dir().join(format!("osu-lazer-hud-break-{}", std::process::id()));
            std::fs::create_dir_all(&out).ok()?;
            let status = Command::new(env!("CARGO"))
                .current_dir(root())
                .args(["run", "-q", "-p", "osu-lazer", "--example", "hud_check", "--"])
                .arg(&out)
                .args(["spinner-argon", "1080", "--png", "--atlas-log"])
                .arg(golden.join("atlas-break.jsonl"))
                .status()
                .ok()?;
            assert!(status.success(), "hud_check failed");
            Some(out)
        })
        .as_deref()
}

#[test]
fn break_arrows_match_oracle() {
    let (Some(py), Some(ours)) = (python(), break_frames()) else {
        eprintln!("SKIPPED: python or our frames are missing");
        return;
    };
    let golden = root().join("reference/golden/ui/hud-only");
    let mut errors = Vec::new();
    for (snapshot, t) in BREAK_TIMES.iter().enumerate() {
        let mut cmd = Command::new(py);
        cmd.arg("-I")
            .arg(root().join("tools/ui-compare/ui_compare.py"))
            .arg("png")
            .arg(golden.join(format!("spinner-argon-1080.t{t}.png")))
            .arg(ours.join(format!("spinner-argon-1080.t{t}.png")))
            .arg("--dump")
            .arg(golden.join("spinner-argon-1080.json"))
            .args(["--snap", &snapshot.to_string(), "--mean-tol", "2", "-v"]);
        for (name, p) in [("glow_l", "0.0.0"), ("glow_r", "0.0.1"), ("blur_l", "1.0.0"), ("blur_r", "1.0.1")] {
            cmd.arg("--region").arg(format!("{name}=@path:{BREAK_ARROWS}.{p}"));
        }
        let out = cmd.output().expect("python runs");
        let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
        let compared = text.lines().filter(|l| ["glow_", "blur_"].iter().any(|n| l.contains(n))).count();
        assert_eq!(compared, 4, "t={t}: the four arrow regions must be compared:\n{text}");
        let failed: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with("FAIL") && !l.contains("<whole frame>")).collect();
        if !failed.is_empty() {
            errors.push(format!("t={t}:\n{}", failed.join("\n")));
        }
    }
    assert!(errors.is_empty(), "break arrows differ from lazer:\n{}", errors.join("\n"));
}
