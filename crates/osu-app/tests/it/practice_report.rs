//! The report's command line, end to end (the report itself is tested in
//! `osu-practice`'s `tests/practice_report.rs`).

use osu_core::{load_playable, Mods};
use osu_judge::ReplayFrame;
use osu_replay::{ApiMod, Osr, SoloScoreInfo};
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

