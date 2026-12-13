//! End-to-end practice report and replay comparison with known input files.
use osu_app::practice_report::report;
use osu_core::{load_playable, Mods};
use osu_judge::ReplayFrame;
use osu_replay::{ApiMod, Osr, SoloScoreInfo};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn test_map(mode: u32) -> Vec<u8> {
    let mut s = format!(
        "osu file format v14\n\n[General]\nMode:{mode}\nStackLeniency:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n"
    );
    for i in 0..40 {
        s.push_str(&format!("256,192,{},1,0\n", 1000 + 500 * i));
    }
    s.into_bytes()
}

fn perfect_frames(map_bytes: &[u8]) -> Vec<ReplayFrame> {
    let map = load_playable(map_bytes, &Mods::none()).unwrap();
    osu_app::autoplay::perfect_frames(&map)
}

fn write_osr(dir: &Path, name: &str, md5: &str, frames: Vec<ReplayFrame>, mods: Vec<ApiMod>) -> PathBuf {
    let mut osr = Osr::new(md5, "tester");
    osr.frames = frames;
    if !mods.is_empty() {
        osr.info = Some(SoloScoreInfo { mods, ..SoloScoreInfo::default() });
    }
    let path = dir.join(name);
    std::fs::write(&path, osr.encode().unwrap()).unwrap();
    path
}

fn write_map(dir: &Path, bytes: &[u8]) -> PathBuf {
    let path = dir.join("map.osu");
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn a_complete_perfect_replay_has_no_weak_sections() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = test_map(0);
    let map = write_map(dir.path(), &bytes);
    let md5 = osu_core::golden::md5_hex(&bytes);
    let replay = write_osr(dir.path(), "perfect.osr", &md5, perfect_frames(&bytes), vec![]);
    let text = report(&map, &replay, None).unwrap();
    assert!(text.contains("Complete (40/40)"), "{text}");
    assert!(!text.contains("--loop "), "{text}");
    assert!(text.contains("miss 0"), "{text}");
}

#[test]
fn a_truncated_replay_is_incomplete_and_later_objects_are_not_misses() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = test_map(0);
    let map = write_map(dir.path(), &bytes);
    let md5 = osu_core::golden::md5_hex(&bytes);
    let mut frames = perfect_frames(&bytes);
    frames.retain(|f| f.time <= 9_000.0);
    let replay = write_osr(dir.path(), "truncated.osr", &md5, frames, vec![]);
    let text = report(&map, &replay, None).unwrap();
    assert!(text.contains("Incomplete at"), "{text}");
    assert!(text.contains("remaining notes are excluded"), "{text}");
    assert!(text.contains("miss 0"), "only judged objects count: {text}");
}

#[test]
fn a_miss_cluster_is_the_top_loop_and_compare_shows_both_replays() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = test_map(0);
    let map = write_map(dir.path(), &bytes);
    let md5 = osu_core::golden::md5_hex(&bytes);
    let good = write_osr(dir.path(), "good.osr", &md5, perfect_frames(&bytes), vec![]);
    let mut frames = perfect_frames(&bytes);
    // No presses around the circles at 11,000..15,500 ms: ten real misses.
    for f in &mut frames {
        if (10_900.0..=15_900.0).contains(&f.time) {
            f.left = false;
            f.right = false;
        }
    }
    let failed = write_osr(dir.path(), "failed.osr", &md5, frames.clone(), vec![]);
    let cut = report(&map, &failed, None).unwrap();
    assert!(cut.contains("Failed at") && cut.contains("miss 7"), "{cut}");
    assert!(!report(&map, &good, Some(&failed)).unwrap().contains("Change from A to B"));
    let nf = ApiMod { acronym: "NF".into(), settings: BTreeMap::new() };
    let bad = write_osr(dir.path(), "bad.osr", &md5, frames, vec![nf]);
    let text = report(&map, &bad, None).unwrap();
    let first_loop = text.lines().find(|l| l.contains("--loop ")).unwrap_or_else(|| panic!("no loop line: {text}"));
    assert!(first_loop.contains("miss 10/"), "top section is the miss cluster: {first_loop}");
    assert_eq!(text.matches("--loop ").count(), 1, "every other candidate overlaps the top window");
    assert!(first_loop.contains("11000"), "loop starts at the cluster: {first_loop}");

    let both = report(&map, &good, Some(&bad)).unwrap();
    assert!(both.contains("good.osr") && both.contains("bad.osr"), "{both}");
    assert!(both.contains("Change from A to B"), "{both}");
    assert!(both.contains("A  miss 0/20") && both.contains("B  miss 10/20"), "{both}");
    let partial = report(&map, &bad, Some(&failed)).unwrap();
    assert!(partial.contains("Recording ends before this section finishes"), "{partial}");
    assert!(both.contains("miss +10"), "B has the ten extra misses: {both}");
}

#[test]
fn md5_mismatch_unsupported_mods_and_other_modes_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = test_map(0);
    let map = write_map(dir.path(), &bytes);
    let md5 = osu_core::golden::md5_hex(&bytes);
    let frames = perfect_frames(&bytes);

    let wrong = write_osr(dir.path(), "wrong.osr", &"0".repeat(32), frames.clone(), vec![]);
    assert!(report(&map, &wrong, None).unwrap_err().contains("different beatmap"));

    let autopilot = write_osr(dir.path(), "ap.osr", &md5, frames.clone(), vec![ApiMod { acronym: "AP".into(), settings: BTreeMap::new() }]);
    let err = report(&map, &autopilot, None).unwrap_err();
    assert!(err.contains("unsupported") && err.contains("AP"), "{err}");

    for acronym in ["RD", "AT", "CN", "AC", "RX", "SV2", "XX"] {
        let odd = write_osr(dir.path(), "unsupported.osr", &md5, frames.clone(), vec![ApiMod { acronym: acronym.into(), settings: BTreeMap::new() }]);
        let err = report(&map, &odd, None).unwrap_err();
        assert!(err.contains(acronym), "{err}");
    }
    let invalid = ApiMod { acronym: "DT".into(), settings: BTreeMap::from([("speed_change".into(), 0.000001.into())]) };
    let invalid = write_osr(dir.path(), "invalid.osr", &md5, frames.clone(), vec![invalid]);
    assert!(report(&map, &invalid, None).unwrap_err().contains("playback rate"));
    let taiko_bytes = test_map(1);
    let taiko_map = write_map(dir.path(), &taiko_bytes);
    let taiko_md5 = osu_core::golden::md5_hex(&taiko_bytes);
    let taiko_replay = write_osr(dir.path(), "taiko.osr", &taiko_md5, frames, vec![]);
    let err = report(&taiko_map, &taiko_replay, None).unwrap_err();
    assert!(err.contains("osu!standard"), "{err}");
}

#[test]
fn command_line_prints_a_comparison_without_a_game_or_settings_file() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = test_map(0);
    let map = write_map(dir.path(), &bytes);
    let md5 = osu_core::golden::md5_hex(&bytes);
    let replay = write_osr(dir.path(), "good.osr", &md5, perfect_frames(&bytes), vec![]);
    let settings = dir.path().join("settings.json");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_osu-app"))
        .env("OSU_RS_SETTINGS", &settings)
        .env("OSU_RS_DIAG_DIR", dir.path())
        .args(["--mute", "--osu"]).arg(map)
        .arg("--practice-report").arg(&replay)
        .arg("--compare").arg(&replay).output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("Change from A to B") && text.contains("Complete (40/40)"), "{text}");
    assert!(!settings.exists());
}

#[test]
fn a_recording_at_double_speed_divides_timing_by_the_rate_and_leaves_sparse_sections_unranked() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = test_map(0);
    let map = write_map(dir.path(), &bytes);
    let md5 = osu_core::golden::md5_hex(&bytes);
    // +40 ms and +80 ms at 2x are +20 and +40 in real time. The miss at 2000 contributes no offset.
    let frames = [(700.0, false), (1040.0, true), (1090.0, false), (1580.0, true), (1620.0, false), (2250.0, false)]
        .map(|(time, left)| ReplayFrame { time, left, right: false, x: 256.0, y: 192.0 });
    let dt = ApiMod { acronym: "DT".into(), settings: BTreeMap::from([("speed_change".into(), 2.0.into())]) };
    let osr = write_osr(dir.path(), "dt.osr", &md5, frames.to_vec(), vec![dt]);
    let text = report(&map, &osr, None).unwrap();
    assert!(text.contains("+30.0 ms (2 hits)  UR 100.0") && text.contains("miss 1"), "{text}");
    assert!(!text.contains("--loop "), "{text}");
}
