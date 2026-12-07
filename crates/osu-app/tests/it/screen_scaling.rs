//! `ScalingMode.Gameplay` in a real offscreen frame: the playfield (and the cursor) lie in the scaled rectangle and are masked to it, the HUD
//! keeps the whole window (lazer: `Player.createGameplayComponents` puts a `ScalingContainer(Gameplay)` around the ruleset only;
//! `ScalingContainer.updateSize` masks a container whose rectangle is not the screen). The oracle's rectangle and mask are compared in
//! osu-lazer's `screen_scaling` test; this one checks that our frame obeys them.
//!
//! Needs a GPU adapter and `.assets/lazer`; a test without them fails (`OSU_RS_ALLOW_SKIP=1` skips).

use std::process::Command;

use crate::common::root;

/// Our linear.osu frame at 6500 ms in Argon, size 1280x720; `settings` is the settings file's JSON.
fn frame(settings: &str) -> Option<image::RgbaImage> {
    let root = root();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("settings.json");
    std::fs::write(&file, settings).unwrap();
    let png = dir.path().join("out.png");
    let out = Command::new(env!("CARGO_BIN_EXE_osu-app"))
        .current_dir(&root)
        .env("OSU_RS_SETTINGS", &file)
        .args(["--mute", "--auto", "--osu", "reference/maps/linear.osu", "--skin", "argon", "--png", png.to_str().unwrap(), "--at", "6500"])
        .output()
        .unwrap();
    if !png.exists() {
        let msg = format!("the frame was not made: {}", String::from_utf8_lossy(&out.stderr));
        assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some(), "{msg}; set OSU_RS_ALLOW_SKIP=1 to skip");
        eprintln!("SKIPPED: {msg}");
        return None;
    }
    Some(image::open(png).unwrap().to_rgba8())
}

fn lit(img: &image::RgbaImage, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> u32 {
    let mut n = 0;
    for yy in y {
        for xx in x.clone() {
            let p = img.get_pixel(xx, yy).0;
            n += u32::from(p[0].max(p[1]).max(p[2]) > 24);
        }
    }
    n
}

/// Gameplay mode with the rectangle x 0.2, y 0.1, w 0.6, h 0.7 of 1280x720 (bottom edge at y = 575.28): the circle's rings that cross the bottom
/// edge are cut there, and the HUD (the score wedge at the top left) stays where it is.
#[test]
fn gameplay_mode_masks_the_playfield_to_its_rectangle() {
    let settings = r#"{"presentation":"lazer","screen_scaling":"Gameplay","scaling_size_x":0.6,"scaling_size_y":0.7,"scaling_position_x":0.5,"scaling_position_y":0.33}"#;
    let Some(img) = frame(settings) else { return };
    assert_eq!((img.width(), img.height()), (1280, 720));
    // playfield columns, rows just inside and just outside the bottom edge
    assert!(lit(&img, 480..780, 560..575) > 40, "the rings reach the bottom edge of the rectangle");
    assert_eq!(lit(&img, 480..780, 577..620), 0, "nothing of the playfield is drawn below it");
    // the HUD is not scaled: the score wedge is at the top left of the whole window
    assert!(lit(&img, 0..320, 10..80) > 500, "the HUD stays on the whole window");
    // without the mode the rings go on below the edge (the control: the cut is the mask)
    let Some(plain) = frame(r#"{"presentation":"lazer"}"#) else { return };
    assert!(lit(&plain, 400..880, 577..640) > 0, "unscaled, the playfield is not cut there");
}
