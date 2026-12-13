//! A bare `--osu` capture (no set folder): the map's background picture shows behind the play, dimmed by
//! `background_dim`, and the objects take the skin's combo colours, not the map's `[Colours]` — a bare `.osu` has
//! no beatmap skin, as in the oracle's player (`tools/lazer-oracle/OracleBeatmap.cs` `GetSkin()` is null there;
//! `fixture.rs` turns map colours off for the same reason).

use crate::common::{game_command_with, root};

#[test]
fn offscreen_scores_3_draws_all_three_ranking_rows() {
    let dir = tempfile::tempdir().unwrap();
    let capture = |scores: &str| {
        let (mut game, _settings) = game_command_with(r#"{"presentation":"lazer"}"#);
        let dest = dir.path().join(scores);
        let out = game.current_dir(root())
            .args(["--screen", "song-select", "--osu", "reference/maps/linear.osu", "--size", "1280x720", "--times", "3000", "--scores", scores, "--png-dir"])
            .arg(&dest).output().unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        image::open(dest.join("frame_00003000.png")).unwrap().to_rgb8()
    };
    let empty = capture("0");
    let ranked = capture("3");
    // Compare each row with the empty ranking, away from the animated carousel and the empty-state text.
    for top in [236, 286, 336] {
        let changed = (top..top + 35).flat_map(|y| (50..540).map(move |x| (x, y)))
            .filter(|&(x, y)| ranked.get_pixel(x, y).0[0].abs_diff(empty.get_pixel(x, y).0[0]) > 30).count();
        assert!(changed > 500, "missing ranking row at y={top} ({changed} changed pixels)");
    }
}

/// One circle at (256, 192) at 10000 ms, a cyan `Combo1`, and a green background picture beside the `.osu`.
const MAP: &str = "osu file format v14\n[General]\nMode:0\nAudioFilename: a.mp3\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n[Events]\n0,0,\"bg.png\",0,0\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[Colours]\nCombo1 : 0,220,220\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";

#[test]
fn bare_osu_capture_shows_the_dimmed_background_and_the_skins_colours() {
    let dir = tempfile::tempdir().unwrap();
    let osu = dir.path().join("test.osu");
    std::fs::write(&osu, MAP).unwrap();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([40, 200, 60, 255])).save(dir.path().join("bg.png")).unwrap();
    let png = dir.path().join("out.png");
    let (mut game, _settings) = game_command_with(r#"{"presentation":"lazer","background_dim":0.8,"beatmap_colours":true}"#);
    let out = game
        .current_dir(root())
        .args(["--auto", "--skin", "argon", "--osu", osu.to_str().unwrap(), "--png", png.to_str().unwrap(), "--at", "9900", "--size", "1280x720"])
        .output()
        .unwrap();
    assert!(out.status.success(), "capture failed: {}", String::from_utf8_lossy(&out.stderr));
    let img = image::open(&png).unwrap().to_rgba8();
    assert_eq!((img.width(), img.height()), (1280, 720));

    // Bottom centre, clear of the playfield and the HUD: the green picture at 20 % brightness (dim 0.8) — present
    // (not the black clear colour) and dimmed (not the picture as it is).
    let bg = img.get_pixel(640, 700).0;
    assert!(bg[1] > 10 && bg[1] < 150, "the dimmed green shows: {bg:?}");
    assert!(bg[1] > bg[0].saturating_add(10) && bg[1] > bg[2].saturating_add(10), "the picture is the green one: {bg:?}");

    // Around the first circle (playfield centre at this size): the Argon ring is orange, the map's cyan
    // must not be what draws.
    let (mut orange, mut cyan) = (0u32, 0u32);
    for y in 240..=480u32 {
        for x in 520..=760u32 {
            let p = img.get_pixel(x, y).0;
            let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
            if r > b + 40 && r > 90 && r > g {
                orange += 1;
            }
            if b > r + 40 && b > 90 && b > g {
                cyan += 1;
            }
        }
    }
    assert!(orange > 100, "the skin's ring is drawn: {orange}");
    assert!(orange > cyan * 3, "the map's colours must not win: orange {orange}, cyan {cyan}");
}
