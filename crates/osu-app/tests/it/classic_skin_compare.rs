//! The legacy painter on lazer's classic skin, playing with the Classic mod (default settings) a perturbed replay, against lazer's own
//! `ui-tree player` dump of the same play. The replay (`reference/golden/linear.CL.mixed.frames.json`) has unhit circles (the early fade), sliders
//! whose result is shown on the tail, a click that note lock refuses (the shake), sliders with a missed head and with a lost tracking.
//!
//! Golden: `reference/golden/ui/mods-cl-classic/linear.json` (gitignored; with the PNGs next to it), made twice with identical output but `wall_ms`:
//!
//! ```text
//! export DOTNET_ROOT=<repo>/.tools/dotnet
//! tools/lazer-oracle/bin/lazer-oracle.exe ui-tree player --map reference/maps/linear.osu --only-present --skin classic --trace --pixels \
//!   --size 1920x1080 --mods CL --replay <ABSOLUTE path of>/reference/golden/linear.CL.mixed.frames.json \
//!   --times 1000,6200,6352,6412,6452,6520,7900,8032,8048,8052,8152,8416,8432,8448,11176,11192,11204,11500,11600,11700,11804,11856,11908,11976,11992,11996 \
//!   -o reference/golden/ui/mods-cl-classic/linear.json
//! ```
//!
//! Ours: `osu-app --fixture` at the gameplay times of the golden's snapshots, then `tools/ui-compare/gameplay_diff.py --strict`: every drawn
//! piece (position, size, angle, alpha, tint), slider body, and sample against lazer's, with the tolerances `STRICT` in that script (float
//! rounding only). `tools/ui-compare/classic_cl_known.json` lists the differences that are not fixed yet, each with its cause;
//! [`classic_skin_cl_compare_has_only_the_known_differences`] passes while exactly those remain (a new one, or a listed one that went away, fails),
//! and [`classic_skin_cl_compare_matches_lazer`] (ignored) fails until the list is empty: `cargo test ... -- --ignored classic_skin_cl_compare_matches`.
//!
//! Needs python with numpy, a GPU adapter, `.assets/lazer-classic` and the golden; a test without them fails (`OSU_RS_ALLOW_SKIP=1` skips).

use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

/// Fails the test, or with `OSU_RS_ALLOW_SKIP=1` prints SKIPPED and returns `true`.
fn missing(what: &str) -> bool {
    assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some(), "{what}; set OSU_RS_ALLOW_SKIP=1 to skip");
    eprintln!("SKIPPED: {what}");
    true
}

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// Runs our side and the strict compare; returns the compare's exit code and its output.
fn compare(fail_on_known: bool) -> Option<(i32, String)> {
    let root = root();
    let golden = root.join("reference/golden/ui/mods-cl-classic/linear.json");
    let frames = root.join("reference/golden/linear.CL.mixed.frames.json");
    let map = root.join("reference/maps/linear.osu");
    for f in [&golden, &frames, &map] {
        if !f.exists() && missing(&format!("{} is missing", f.display())) {
            return None;
        }
    }
    let Some(py) = python() else {
        missing("python is not on the PATH");
        return None;
    };
    let dump: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&golden).unwrap()).unwrap();
    // the gameplay times lazer really captured (its clock is up to 2 ms off the 4 ms grid after the lead-in); the first snapshot is the background frame
    let times: Vec<String> =
        dump["snapshots"].as_array().unwrap().iter().filter(|s| s["time"].as_f64() != Some(1000.0)).map(|s| format!("{:.4}", s["gameplay_time"].as_f64().unwrap())).collect();
    assert!(times.len() >= 20, "the golden has {} snapshots", times.len());
    let out = tempfile::tempdir().unwrap();
    let ours = Command::new(env!("CARGO_BIN_EXE_osu-app"))
        .current_dir(&root)
        .args(["--osu", map.to_str().unwrap(), "--skin", "classic", "--size", "1920x1080", "--fixture", out.path().to_str().unwrap(), "--fixture-name", "ours", "--mods", "CL"])
        .args(["--replay", frames.to_str().unwrap(), "--times", &times.join(",")])
        .output()
        .expect("run osu-app");
    if !ours.status.success() {
        let text = format!("{}{}", String::from_utf8_lossy(&ours.stdout), String::from_utf8_lossy(&ours.stderr));
        if missing(&format!("osu-app --fixture failed (no GPU adapter, or no .assets/lazer-classic?):
{}", text.lines().last().unwrap_or(""))) {
            return None;
        }
    }
    let mut cmd = Command::new(py);
    cmd.current_dir(&root)
        .arg(root.join("tools/ui-compare/gameplay_diff.py"))
        .args([golden.to_str().unwrap(), out.path().join("ours.json").to_str().unwrap(), "--no-png", "--strict", "--known"])
        .arg(root.join("tools/ui-compare/classic_cl_known.json"));
    if fail_on_known {
        cmd.arg("--fail-on-known");
    }
    let r = cmd.output().expect("run gameplay_diff.py");
    let text = format!("{}{}", String::from_utf8_lossy(&r.stdout), String::from_utf8_lossy(&r.stderr));
    Some((r.status.code().unwrap_or(-1), text))
}

fn tail(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| l.starts_with("STRICT") || l.starts_with("strict") || l.contains("Error") || l.contains("Traceback")).collect();
    lines.join("\n")
}

#[test]
fn classic_skin_cl_compare_has_only_the_known_differences() {
    let Some((code, text)) = compare(false) else { return };
    let summary = tail(&text);
    eprintln!("{summary}");
    assert_eq!(code, 0, "the classic-skin Classic play differs from lazer's beyond the known list (exit {code}; 1 new difference, 3 a listed one went away):\n{summary}");
}

/// Fails (on purpose) while `tools/ui-compare/classic_cl_known.json` lists a difference: the Rust code is what has to change, not the tolerances.
#[test]
#[ignore = "fails until every difference in tools/ui-compare/classic_cl_known.json is fixed"]
fn classic_skin_cl_compare_matches_lazer() {
    let Some((code, text)) = compare(true) else { return };
    let summary = tail(&text);
    assert_eq!(code, 0, "the classic-skin Classic play differs from lazer's (exit {code}):\n{summary}");
}
