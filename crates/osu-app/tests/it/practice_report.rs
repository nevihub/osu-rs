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

// lazer: DrawableHitCircle.cs DrawableHitCircle.UpdateHitStateTransforms
// A head hit at 6000 ms fades over 800 ms, or 60 ms with animations off.
// Its presence at the 6499 ms update decides if Classic blocks the next press.
const CLASSIC: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:2\nApproachRate:8\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,192,6000,2,0,L|380:192,3,280\n118,192,6500,1,0\n300,250,9800,1,0\n";

fn classic_frames() -> Vec<ReplayFrame> {
    let f = |time, x, left, right| ReplayFrame { time, x, y: 192.0, left, right };
    vec![
        f(4500.0, 100.0, false, false),
        f(5800.0, 100.0, false, false),
        f(6000.0, 100.0, true, false),
        f(6010.0, 100.0, false, false),
        f(6499.0, 118.0, false, false),
        f(6500.0, 118.0, false, true),
        f(6520.0, 118.0, false, false),
        ReplayFrame { time: 9800.0, x: 300.0, y: 250.0, left: true, right: false },
        f(10400.0, 118.0, false, false),
    ]
}

#[test]
fn classic_timeline_uses_the_players_hit_animations_for_mistake_navigation() {
    use osu_app::replay_analysis::EventKind;
    use osu_app::replay_stats::ReplayStatsHolder;
    use std::sync::Arc;

    let map = Arc::new(load_playable(CLASSIC, &Mods::from_codes("CL").unwrap()).unwrap());
    let original = osu_app::settings::current().hit_animations;
    for enabled in [false, true] {
        osu_app::settings::update_live(|s| s.hit_animations = enabled);
        let replay = osu_app::offscreen::Replay::from_frames(&map, &classic_frames());
        let mut holder = ReplayStatsHolder::for_player(&replay, &map, &Default::default());
        osu_app::settings::update_live(|s| s.hit_animations = original);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while holder.analysis().is_none() {
            assert!(std::time::Instant::now() < deadline, "the analysis thread never delivered");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let analysis = holder.analysis().unwrap();
        let miss = analysis.next_event_after(6400.0, &[EventKind::Miss]);
        assert_eq!(miss.map(|m| (m.object_index, m.time)), enabled.then_some((1, 6500.0)));
    }
}

#[test]
fn classic_report_uses_the_same_hit_animations_for_both_recordings() {
    let dir = tempfile::tempdir().unwrap();
    let map = write_map(dir.path(), CLASSIC);
    let md5 = osu_core::golden::md5_hex(CLASSIC);
    let mods = vec![ApiMod { acronym: "CL".into(), settings: Default::default() }];
    let replay = write_osr(dir.path(), "classic.osr", &md5, classic_frames(), mods);
    let settings = dir.path().join("settings.json");
    for enabled in [false, true] {
        let config = format!(r#"{{"hit_animations":{enabled}}}"#);
        std::fs::write(&settings, &config).unwrap();
        let output = std::process::Command::new(env!("CARGO_BIN_EXE_osu-app"))
            .env("OSU_RS_SETTINGS", &settings)
            .env("OSU_RS_DIAG_DIR", dir.path())
            .args(["--mute", "--osu"]).arg(&map)
            .arg("--practice-report").arg(&replay)
            .arg("--compare").arg(&replay).output().unwrap();
        assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
        let report = String::from_utf8(output.stdout).unwrap();
        let expected = if enabled { "miss 1" } else { "miss 0" };
        assert_eq!(report.matches(expected).count(), 2, "{report}");
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), config);
    }
}
