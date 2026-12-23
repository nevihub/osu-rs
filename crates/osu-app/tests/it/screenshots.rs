//! The real screenshot settings, request and encoder against ScreenshotManager's saved images.
use crate::common::golden;
use image::{Rgba, RgbaImage};
use osu_app::lazer_settings::apply_change;
use osu_app::screenshot::{self, Shot};
use osu_app::settings::{Presentation, Settings};
use osu_lazer::settings::model::SettingChange;
use std::fs;
use std::sync::Barrier;

const STAMP: &str = "2026-12-07_10-00-00";

#[test]
fn settings_produce_lazers_codec_pixels_and_cursor_visibility() {
    let Some(g) = golden("reference/golden/screenshots/screenshots.json") else { return };
    assert_eq!(screenshot::JPEG_QUALITY, g["jpeg_quality"].as_u64().unwrap() as u8);
    let dir = tempfile::tempdir().unwrap();
    let mut seen = [[false; 2]; 2];
    for row in g["rows"].as_array().unwrap() {
        let index = match row["format"].as_str().unwrap() {
            "Jpg" => 0,
            "Png" => 1,
            other => panic!("unexpected screenshot format {other}"),
        };
        let cursor = row["show_cursor"].as_bool().unwrap();
        assert!(!std::mem::replace(&mut seen[index][usize::from(cursor)], true));
        let mut settings = Settings {
            presentation: Presentation::Lazer,
            screenshot_png: index == 0,
            screenshot_cursor: !cursor,
            ..Settings::default()
        };
        assert!(apply_change(&mut settings, &SettingChange::Choice("screenshot_format", index), &[], &[]));
        assert!(apply_change(&mut settings, &SettingChange::Flag("screenshot_cursor", cursor), &[], &[]));
        let saved = Settings::from_json(&settings.to_json(), &Settings::default());
        let mut visibility = vec![screenshot::cursor_visible()];
        screenshot::request_with_settings(&saved);
        visibility.push(screenshot::cursor_visible());
        let shot = screenshot::take_wanted().unwrap();
        visibility.push(screenshot::cursor_visible());
        assert!(screenshot::take_wanted().is_none());
        visibility.dedup();
        assert_eq!(serde_json::json!(visibility), row["visibility"]);

        // DummyRenderer's blank frame is transparent black. The live display
        // supplies opaque RGBA. Check both paths (opaque pixels below).
        let path = shot.save_in(dir.path(), &RgbaImage::new(1, 1), STAMP).unwrap();
        assert!(path.file_name().unwrap().to_str().unwrap().ends_with(row["extension"].as_str().unwrap()));
        let bytes = fs::read(path).unwrap();
        let codec = match image::guess_format(&bytes).unwrap() {
            image::ImageFormat::Jpeg => "JPEG",
            image::ImageFormat::Png => "PNG",
            other => panic!("unexpected codec {other:?}"),
        };
        assert_eq!(codec, row["codec"]);
        let image = image::load_from_memory(&bytes).unwrap().to_rgba8();
        assert_eq!(image.width(), row["width"].as_u64().unwrap() as u32);
        assert_eq!(image.height(), row["height"].as_u64().unwrap() as u32);
        assert_eq!(serde_json::json!(image.get_pixel(0, 0).0), row["rgba"]);
    }
    assert_eq!(seen, [[true; 2]; 2]);
}

#[test]
fn lazer_names_pixels_and_notifications() {
    let dir = tempfile::tempdir().unwrap();
    let img = RgbaImage::from_pixel(8, 8, Rgba([200, 100, 50, 255]));
    let j = Shot::Jpg.save_in(dir.path(), &img, STAMP).unwrap();
    let p = Shot::Png.save_in(dir.path(), &img, STAMP).unwrap();
    assert_eq!(j.file_name().unwrap(), "osu_2026-12-07_10-00-00.jpg");
    assert_eq!(p.file_name().unwrap(), "osu_2026-12-07_10-00-00.png");
    for i in 1..=2 {
        let next = Shot::Jpg.save_in(dir.path(), &img, STAMP).unwrap();
        assert_eq!(next.file_name().unwrap().to_str().unwrap(), format!("osu_{STAMP}-{i}.jpg"));
    }
    assert!(image::open(&j).unwrap().to_rgb8().get_pixel(3, 3).0[0].abs_diff(200) < 6);
    assert_eq!(image::open(&p).unwrap().to_rgba8(), img);
    assert_eq!(screenshot::saved_text("a.jpg"), "Screenshot saved! Click to view.\na.jpg");
}

#[test]
fn stable_counts_from_the_highest_png_number() {
    let dir = tempfile::tempdir().unwrap();
    let img = RgbaImage::from_pixel(4, 3, Rgba([10, 20, 30, 255]));
    let save = || Shot::Stable.save_in(dir.path(), &img, STAMP).unwrap();
    assert_eq!(save().file_name().unwrap(), "screenshot001.png");
    let second = save();
    assert_eq!(second.file_name().unwrap(), "screenshot002.png");
    assert_eq!(image::open(second).unwrap().to_rgba8(), img);
    for name in ["screenshot007.png", "notes.txt", "screenshotx.png", "screenshot111.jpg"] {
        fs::write(dir.path().join(name), []).unwrap();
    }
    assert_eq!(save().file_name().unwrap(), "screenshot008.png");
    fs::write(dir.path().join("screenshot999.png"), []).unwrap();
    assert_eq!(save().file_name().unwrap(), "screenshot1000.png");
}

#[test]
fn simultaneous_saves_cannot_overwrite_a_previous_frame() {
    for shot in [Shot::Png, Shot::Stable] {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let taken = dir.join(if shot == Shot::Png { format!("osu_{STAMP}.png") } else { "screenshot001.png".into() });
        fs::write(&taken, b"keep").unwrap();
        let start = &Barrier::new(4);
        std::thread::scope(|scope| {
            let saves: Vec<_> = (1..=4u8).map(|value| scope.spawn(move || {
                let img = RgbaImage::from_pixel(32, 32, Rgba([value, 2, 3, 255]));
                start.wait();
                (shot.save_in(dir, &img, STAMP).unwrap(), img)
            })).collect();
            let results: Vec<_> = saves.into_iter().map(|s| s.join().unwrap()).collect();
            for (path, img) in results {
                assert_eq!(image::open(path).unwrap().to_rgba8(), img);
            }
        });
        assert_eq!(fs::read(taken).unwrap(), b"keep");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 5);
    }
}

#[test]
fn failed_encoding_does_not_leave_a_partial_image() {
    let tmp = tempfile::tempdir().unwrap();
    assert!(Shot::Png.save_in(tmp.path(), &RgbaImage::new(0, 0), STAMP).is_err());
    assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 0);
}

#[test]
fn paused_and_failed_plays_capture_the_menu_cursor_only_when_requested() {
    use osu_app::{lazer_play::PlayMenus, menu_cursor};
    use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
    use osu_lazer::overlay::PlayInfo;
    use osu_render::{FontStore, RenderConfig, Renderer, Scene};

    let Some(g) = golden("reference/golden/screenshots/screenshots.json") else { return };
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer menu cursor texture");
        return;
    };
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(400, 240, RenderConfig::default())) else {
        skipped!("offscreen rendering for the pause cursor");
        return;
    };
    let (audio, _device) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let mut menus = PlayMenus::new(FontStore::new(100.0), &assets, [400.0, 240.0], None, None);
    let info = PlayInfo { progress: None, accuracy: None };
    let tmp = tempfile::tempdir().unwrap();
    for fail in [false, true] {
        if fail {
            menus.show_fail(0, info);
        } else {
            menus.show_pause(0, info);
        }
        menus.mouse_move(80.0, 60.0);
        for row in g["rows"].as_array().unwrap() {
            let mut settings = Settings { presentation: Presentation::Lazer, ..Settings::default() };
            let png = row["format"] == "Png";
            let show = row["show_cursor"].as_bool().unwrap();
            apply_change(&mut settings, &SettingChange::Choice("screenshot_format", usize::from(png)), &[], &[]);
            apply_change(&mut settings, &SettingChange::Flag("screenshot_cursor", show), &[], &[]);
            screenshot::request_with_settings(&settings);
            menus.frame(&audio);
            assert!(menus.draws_menu_cursor(), "the OS cursor must stay hidden during a capture");
            // Render the real top layer by itself. The changing fade of the menu
            // below it must not register as a cursor pixel.
            menus.draw(&mut Scene::new());
            let mut top = Scene::new();
            let visible = row["visibility"].as_array().unwrap().iter().all(|v| v == true);
            assert_eq!(menu_cursor::paint(&mut top, [0.0, 0.0]), visible);
            screenshot::before_frame(&mut renderer);
            renderer.render(&top).unwrap();
            let copy = renderer.take_capture().expect("one captured frame");
            let shot = screenshot::take_wanted().unwrap();
            assert!(screenshot::cursor_visible());
            let path = shot.save_in(tmp.path(), &copy.finish().unwrap(), STAMP).unwrap();
            let img = image::open(path).unwrap().to_rgb8();
            let lit = img.enumerate_pixels().any(|(x, y, pixel)| {
                (80..110).contains(&x) && (60..92).contains(&y) && pixel.0.iter().any(|c| *c > 96)
            });
            assert_eq!(lit, visible, "failed={fail}, png={png}, show={show}");
        }
        menus.mouse_leave();
        menus.frame(&audio);
        menus.draw(&mut Scene::new());
        assert!(!menu_cursor::paint(&mut Scene::new(), [0.0, 0.0]));
        menus.hide_all();
        assert!(!menus.draws_menu_cursor());
    }
}

#[test]
fn replay_controls_keep_their_own_pointer_through_a_screenshot() {
    use osu_app::{lazer_replay::ReplayMenus, menu_cursor};
    use osu_lazer::replay_overlay::ReplayMessage;
    use osu_render::{FontStore, Scene};
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer menu cursor texture");
        return;
    };
    let message = ReplayMessage { username: "autoplay".into(), title: "A - B [C]".into(), date: "7 December 2026 8:05 PM".into() };
    let mut menus = ReplayMenus::new(FontStore::new(100.0), &assets, [1366.0, 768.0], &message, true);
    let frame = |menus: &mut ReplayMenus| {
        menus.frame(Some(60.0));
        menus.draw(&mut Scene::new(), true);
        menu_cursor::paint(&mut Scene::new(), [0.0, 0.0])
    };
    assert!(menus.draws_menu_cursor());
    assert!(!frame(&mut menus));
    menus.mouse_move(88.0, 120.0);
    assert!(!frame(&mut menus), "the first fade-in frame starts transparent");
    std::thread::sleep(std::time::Duration::from_millis(1));
    assert!(frame(&mut menus));
    menus.draw(&mut Scene::new(), false);
    assert!(!menu_cursor::paint(&mut Scene::new(), [0.0, 0.0]), "a paused replay defers to the pause overlay");
    for show in [false, true] {
        screenshot::request_with_settings(&Settings {
            presentation: Presentation::Lazer, screenshot_cursor: show, ..Settings::default()
        });
        assert_eq!(frame(&mut menus), show);
        assert!(screenshot::take_wanted().is_some());
        assert!(frame(&mut menus), "the cursor returns without requiring motion");
    }
    menus.mouse_leave();
    assert!(!frame(&mut menus));
}
