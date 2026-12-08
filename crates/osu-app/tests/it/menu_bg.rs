//! Tests for `OsuSetting.MenuBackgroundSource` (`BackgroundScreenDefault`) in `osu-app`.

use crate::common::root;
use osu_app::menu_bg::{MenuBackground, MenuBgInputs, load_target_picture};
use osu_app::render_thread::RenderHost;
use osu_lazer::main_menu::background::{BackgroundSource, MenuBackgroundTarget, NEXT_DELAY_MS};
use osu_library::Library;
use osu_render::Renderer;
use std::path::Path;
use std::sync::Arc;

fn write_solid_png(path: &Path, rgba: [u8; 4]) {
    let img = image::RgbaImage::from_pixel(16, 16, image::Rgba(rgba));
    img.save_with_format(path, image::ImageFormat::Png).expect("save png");
}

fn fake_library_with_bgs(dir: &Path) -> Arc<Library> {
    let osu_bytes = std::fs::read(root().join("reference/maps/linear.osu")).expect("reference map");
    let osu_hash = format!("{:064x}", 1);
    let osu_dir = dir.join("files").join(&osu_hash[0..1]).join(&osu_hash[0..2]);
    std::fs::create_dir_all(&osu_dir).unwrap();
    std::fs::write(osu_dir.join(&osu_hash), &osu_bytes).unwrap();

    let mut sets = Vec::new();
    for (idx, (bg_name, color)) in [
        ("bg_red.png", Some([220u8, 30, 30, 255])),
        ("bg_blue.png", Some([30u8, 60, 220, 255])),
        ("", None),
    ]
    .iter()
    .enumerate()
    {
        let mut files = serde_json::Map::new();
        if let Some(rgba) = color {
            let h = format!("{:064x}", idx + 10);
            let p = dir.join("files").join(&h[0..1]).join(&h[0..2]);
            std::fs::create_dir_all(&p).unwrap();
            write_solid_png(&p.join(&h), *rgba);
            files.insert((*bg_name).to_string(), serde_json::json!(h));
        }
        sets.push(serde_json::json!({
            "online_id": idx + 1,
            "title": format!("Song {idx}"),
            "artist": "Tester",
            "creator": "me",
            "files": files,
            "difficulties": [{
                "difficulty_name": "Normal",
                "md5": format!("md5_{idx}"),
                "osu_sha256": osu_hash,
                "audio_file": "a.mp3",
                "background_file": bg_name,
                "length_ms": 60000.0,
                "bpm": 180.0,
                "star_rating": 3.0
            }]
        }));
    }

    let index = serde_json::json!({
        "schema": 1,
        "files_root": dir.join("files"),
        "set_count": sets.len(),
        "difficulty_count": sets.len(),
        "sets": sets,
    });
    let ip = dir.join("index.json");
    std::fs::write(&ip, index.to_string()).unwrap();
    Arc::new(Library::open(Some(&ip), &dir.join("songs")).unwrap())
}

#[test]
fn each_background_source_setting_chooses_the_right_picture() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = fake_library_with_bgs(tmp.path());
    let assets = root().join(".assets/lazer");
    if !assets.is_dir() {
        return;
    }

    // Custom skin with a distinctive green menu-background.png
    let skin_dir = tmp.path().join("custom_skin");
    std::fs::create_dir_all(&skin_dir).unwrap();
    write_solid_png(&skin_dir.join("menu-background.png"), [20, 200, 40, 255]);
    let skin_path = skin_dir.to_string_lossy().into_owned();

    // Custom skin without menu-background -> falls back to default menu-background-N
    let empty_skin_dir = tmp.path().join("empty_skin");
    std::fs::create_dir_all(&empty_skin_dir).unwrap();
    let empty_skin_path = empty_skin_dir.to_string_lossy().into_owned();

    // 1. BackgroundSource::Skin + default skin ("argon") -> Menu/menu-background-7
    let t_default = MenuBackgroundTarget::resolve(
        BackgroundSource::Skin,
        Some("argon"),
        true,
        Some((0, "bg_red.png")),
        6,
        false,
    );
    let (px_default, _) = load_target_picture(&t_default, &lib, &assets).expect("default texture");
    let expected_default = image::open(assets.join("Textures.Menu.menu-background-7.jpg"))
        .unwrap()
        .to_rgba8()
        .into_raw();
    assert_eq!(px_default, expected_default);

    // 2. BackgroundSource::Skin + custom skin with menu-background.png -> skin's green picture
    let t_skin = MenuBackgroundTarget::resolve(
        BackgroundSource::Skin,
        Some(&skin_path),
        false,
        Some((0, "bg_red.png")),
        6,
        false,
    );
    let (px_skin, size_skin) = load_target_picture(&t_skin, &lib, &assets).expect("skin texture");
    assert_eq!(size_skin, [16, 16]);
    assert_eq!(&px_skin[0..4], &[20, 200, 40, 255]);

    // 3. BackgroundSource::Skin + custom skin without menu-background -> fallback Menu/menu-background-7
    let t_skin_fb = MenuBackgroundTarget::resolve(
        BackgroundSource::Skin,
        Some(&empty_skin_path),
        false,
        Some((0, "bg_red.png")),
        6,
        false,
    );
    let (px_skin_fb, _) = load_target_picture(&t_skin_fb, &lib, &assets).expect("skin fallback");
    assert_eq!(px_skin_fb, expected_default);

    // 4. BackgroundSource::Beatmap -> beatmap 0's red picture
    let t_beatmap = MenuBackgroundTarget::resolve(
        BackgroundSource::Beatmap,
        Some(&skin_path),
        false,
        Some((0, "bg_red.png")),
        6,
        false,
    );
    let (px_beatmap, size_beatmap) = load_target_picture(&t_beatmap, &lib, &assets).expect("beatmap texture");
    assert_eq!(size_beatmap, [16, 16]);
    assert_eq!(&px_beatmap[0..4], &[220, 30, 30, 255]);

    // 5. BackgroundSource::BeatmapWithStoryboard (no storyboard) -> beatmap 1's blue picture
    let t_sb = MenuBackgroundTarget::resolve(
        BackgroundSource::BeatmapWithStoryboard,
        Some(&skin_path),
        false,
        Some((1, "bg_blue.png")),
        6,
        false,
    );
    let (px_sb, size_sb) = load_target_picture(&t_sb, &lib, &assets).expect("storyboard-fallback texture");
    assert_eq!(size_sb, [16, 16]);
    assert_eq!(&px_sb[0..4], &[30, 60, 220, 255]);

    // 6. BackgroundSource::Beatmap with a beatmap that has no background -> fallback Menu/menu-background-7
    let t_no_bg = MenuBackgroundTarget::resolve(
        BackgroundSource::Beatmap,
        Some(&skin_path),
        false,
        Some((2, "")),
        6,
        false,
    );
    let (px_no_bg, _) = load_target_picture(&t_no_bg, &lib, &assets).expect("beatmap fallback");
    assert_eq!(px_no_bg, expected_default);
}

#[test]
fn song_change_under_beatmap_setting_waits_500ms_and_fades_out_old_over_800ms() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = fake_library_with_bgs(tmp.path());
    let assets = root().join(".assets/lazer");
    if !assets.is_dir() {
        return;
    }

    let Ok(renderer) = pollster::block_on(Renderer::new_offscreen(64, 64, osu_render::RenderConfig::default())) else {
        return;
    };
    let mut host = RenderHost::new(renderer, false);
    let mut bg = MenuBackground::new();
    bg.set_display(6);

    let inputs_a = MenuBgInputs {
        source: BackgroundSource::Beatmap,
        skin: None,
        beatmap: Some((0, "bg_red.png".into())),
        intro_is_welcome: false,
    };

    // Initial load: appears immediately at t = 0
    bg.pump(&mut host, &lib, &assets, &inputs_a, 0.0);
    assert!(matches!(
        bg.active_target(),
        Some(MenuBackgroundTarget::Beatmap { set: 0, .. })
    ));
    assert_eq!(bg.active_layers(), vec![(0, 1.0)]);

    // Rapid switch A -> B -> A before 500 ms elapses: cancels B and keeps A
    let inputs_b = MenuBgInputs {
        source: BackgroundSource::Beatmap,
        skin: None,
        beatmap: Some((1, "bg_blue.png".into())),
        intro_is_welcome: false,
    };
    bg.pump(&mut host, &lib, &assets, &inputs_b, 16.0);
    assert!(matches!(
        bg.pending_target(),
        Some(MenuBackgroundTarget::Beatmap { set: 1, .. })
    ));
    bg.pump(&mut host, &lib, &assets, &inputs_a, 16.0);
    assert!(bg.pending_target().is_none());
    assert!(matches!(
        bg.active_target(),
        Some(MenuBackgroundTarget::Beatmap { set: 0, .. })
    ));

    // Real song change A -> B: queued for 500 ms, then decoded and faded
    bg.pump(&mut host, &lib, &assets, &inputs_b, 0.0);
    bg.pump(&mut host, &lib, &assets, &inputs_b, NEXT_DELAY_MS - 10.0);
    assert!(matches!(
        bg.active_target(),
        Some(MenuBackgroundTarget::Beatmap { set: 0, .. })
    ));

    // Cross the 500 ms threshold and let the worker finish decoding
    bg.pump(&mut host, &lib, &assets, &inputs_b, 20.0);
    for _ in 0..1000 {
        if matches!(
            bg.active_target(),
            Some(MenuBackgroundTarget::Beatmap { set: 1, .. })
        ) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
        bg.pump(&mut host, &lib, &assets, &inputs_b, 0.0);
    }
    assert!(matches!(
        bg.active_target(),
        Some(MenuBackgroundTarget::Beatmap { set: 1, .. })
    ));
    // New layer (slot 1) is behind at 1.0; old layer (slot 0) is on top at 1.0 before fading
    let layers = bg.active_layers();
    assert_eq!(layers.len(), 2);
    assert_eq!(layers[0], (1, 1.0));
    assert!((layers[1].1 - 1.0).abs() < 1e-6);

    // Mid-fade (400 ms): old layer fades with OutQuint
    bg.pump(&mut host, &lib, &assets, &inputs_b, 400.0);
    let layers = bg.active_layers();
    assert_eq!(layers.len(), 2);
    assert!(layers[1].1 > 0.0 && layers[1].1 < 0.1);

    // After 800 ms: old layer has expired, only the new song's background remains
    bg.pump(&mut host, &lib, &assets, &inputs_b, 400.0);
    assert_eq!(bg.active_layers(), vec![(1, 1.0)]);
}
