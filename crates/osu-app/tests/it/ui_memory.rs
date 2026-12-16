//! A session of ten plays keeps the UI pictures it has: the per-play cover and a user skin's pictures are freed when their owner
//! goes, so the atlas page count and the pictures the registry holds after play 10 are those after play 1.
//!
//! lazer: LargeTextureStore (a cover's texture is purged when every consumer let go), Skin.Dispose (a skin's textures go with it).

use osu_app::input::{InputFrame, Judging};
use osu_app::lazer_field::{FieldView, LazerField};
use osu_app::play::PlayMode;
use osu_core::{load_playable, Mods};
use osu_lazer::argon::SkinKind;
use osu_render::{Corners, RenderConfig, Renderer, Scene, UiQuad, UiTexture};
use osu_ui::Texture;
use std::sync::Arc;

fn skin_stack(colour: u8) -> (tempfile::TempDir, osu_skin::SkinStack) {
    let dir = tempfile::tempdir().expect("temp folder");
    for name in ["hitcircle.png", "hitcircleoverlay.png", "approachcircle.png"] {
        image::RgbaImage::from_pixel(128, 128, image::Rgba([colour, 80, 80, 255])).save(dir.path().join(name)).expect("picture");
    }
    let user = osu_skin::Skin::from_folder(dir.path(), osu_skin::SkinOptions::default()).expect("skin folder");
    (dir, osu_skin::SkinStack::new(user, None))
}

fn frame_with(r: &mut Renderer, cover: Option<&Texture>) {
    let mut scene = Scene::new();
    let quad = Corners { tl: [0.0, 0.0], tr: [60.0, 0.0], bl: [0.0, 12.0], br: [60.0, 12.0] };
    let colour = Corners::splat([1.0; 4]);
    scene.ui_quad(&UiQuad::new(cover.map_or(UiTexture::White, |c| UiTexture::Image(c.image())), quad, colour));
    r.render(&scene).expect("frame");
    r.settle();
}

#[test]
fn ten_plays_keep_the_pictures_of_one() {
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are not here");
        return;
    };
    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(64, 16, RenderConfig::default())) else {
        skipped!("no GPU adapter");
        return;
    };
    let bytes = std::fs::read(crate::common::manifest_dir().join("../../reference/maps/linear.osu")).expect("reference map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let t = map.objects[0].start_time - 400.0;

    let mut field = LazerField::load(&assets).expect("lazer's playfield fonts and textures");
    let mut snapshots = Vec::new();
    let mut skin_dirs = Vec::new();
    for play in 0..10u8 {
        // a skin change (play 5 and the last): the old skin's pictures go with it
        if play == 0 || play == 5 {
            let (dir, stack) = skin_stack(40 + play);
            skin_dirs.push(dir);
            r.prewarm_new_ui_images(|_| field.load_skin_stack(&format!("skin{play}"), stack).expect("skin"));
            field.set_skin(SkinKind::Legacy);
        }
        field.begin_play();
        let mut mode = PlayMode::new(Arc::clone(&map));
        mode.frame(t, &InputFrame::default());
        field.update(&mut mode, &FieldView { map: &map, mesh_id_base: 0, t, window: [1280.0, 720.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
        // the loader's cover (a picture per play, different pixels each time) and the resume overlay's blank picture
        let px: Vec<u8> = (0..600 * 120).flat_map(|i| [play, (i % 251) as u8, 7, 255]).collect();
        let cover = Texture::from_rgba_large("cover", "beatmap", px, 600, 120, 2.0).expect("cover");
        let _blank = osu_lazer::resume::resume_no_trail();
        frame_with(&mut r, Some(&cover));
        let shown = r.ui_atlas_counts().1;
        assert_eq!(shown, 1, "play {play}: the shown cover is the one texture of its own");
        drop(cover);
        field.end_play();
        frame_with(&mut r, None); // the frame after the play drains the release queue
        let (pages, own) = r.ui_atlas_counts();
        let (pictures, bytes) = osu_render::ui_registry_stats();
        println!("ui memory: after play {}: atlas pages {pages}, own textures {own}, registry pictures {pictures}, registry bytes {bytes}", play + 1);
        snapshots.push((pages, own, pictures, bytes));
    }
    let (first, last) = (snapshots[0], snapshots[9]);
    assert_eq!(last.0, first.0, "atlas pages after play 10 equal those after play 1");
    assert_eq!(last.1, 0, "no cover texture is alive once no play shows one");
    assert_eq!(last.2, first.2, "registry pictures after play 10 equal those after play 1");
    assert_eq!(last.3, first.3, "registry bytes after play 10 equal those after play 1");
}

/// Ten visits of the player loader and the results screen of one map take the places and pictures of one: the glyphs a visit draws
/// are the same textures the visit before drew (framework: `TextureStore.Get` caches a texture by name).
#[test]
fn ten_loader_and_results_visits_keep_the_places_and_pictures_of_one() {
    use osu_app::lazer_flow::Flow;
    use osu_lazer::player_loader::{LoaderBeatmap, LoaderConfig, LoaderSettings};
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are not here");
        return;
    };
    let mut flow = Flow::new(Some(assets));
    let mut snapshots = Vec::new();
    for visit in 0..10 {
        let beatmap = LoaderBeatmap { title: "Visit".into(), artist: "Fixture".into(), difficulty_name: "Standard".into(), mapper: "Fixture".into(), ..Default::default() };
        flow.begin_loader([1280.0, 720.0], &beatmap, &LoaderSettings::default(), LoaderConfig { require_active_window: false, ..Default::default() }, None, 0.0).expect("loader");
        let run = flow.loader.as_mut().expect("loader run");
        let mut scene = Scene::new();
        for time in (0..=1500).step_by(50) {
            run.set_manual_clock(f64::from(time));
            run.frame();
            run.draw(&mut scene);
        }
        flow.loader = None;
        flow.begin_results_with([1280.0, 720.0], osu_lazer::results::slice::oracle_score(), Vec::new(), Default::default(), osu_lazer::results::screen::ScreenConfig::default()).expect("results");
        let run = flow.results.as_mut().expect("results run");
        for time in (0..=1500).step_by(50) {
            run.set_manual_clock(f64::from(time));
            run.frame();
            run.draw(&mut scene);
        }
        flow.results = None;
        let (pictures, bytes) = osu_render::ui_registry_stats();
        let places = osu_render::ui_places_taken();
        println!("ui memory: after visit {}: atlas places {places}, registry pictures {pictures}, registry bytes {bytes}", visit + 1);
        snapshots.push((places, pictures, bytes));
    }
    assert_eq!(snapshots[9], snapshots[1], "visit 10 takes no place and keeps no picture that visit 2 did not (visit 1 may add the glyphs it draws first)");
    assert!(snapshots[9].0 - snapshots[0].0 < 40, "the first visit's later glyphs are few: {snapshots:?}");
}

fn digit_stack(width: u32, colour: u8) -> (tempfile::TempDir, osu_skin::SkinStack) {
    let dir = tempfile::tempdir().expect("temp folder");
    for d in 0..10 {
        image::RgbaImage::from_pixel(width, 16, image::Rgba([colour, 90, d, 255])).save(dir.path().join(format!("score-{d}.png"))).expect("picture");
    }
    image::RgbaImage::from_pixel(64, 8, image::Rgba([colour, 20, 20, 255])).save(dir.path().join("scorebar-bg.png")).expect("picture");
    let user = osu_skin::Skin::from_folder(dir.path(), osu_skin::SkinOptions::default()).expect("skin folder");
    (dir, osu_skin::SkinStack::new(user, None))
}

/// 100 reads of two alternating file skins leave the HUD tree the stores of one skin (the store number is a `u8`), and the pictures of
/// the skin before are freed. The text of the skin read last is drawn with its own digits: see osu-lazer's `legacy_store_reload`.
#[test]
fn a_hundred_alternating_file_skin_hud_loads_keep_the_font_stores_bounded() {
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are not here");
        return;
    };
    let mut hud = osu_app::lazer_hud::LazerHud::load(&assets).expect("lazer's HUD");
    let base = hud.font_store_count();
    let mut dirs = Vec::new();
    let mut first_pictures = None;
    for load in 0..100u32 {
        let (dir, stack) = digit_stack(if load % 2 == 0 { 20 } else { 30 }, (load % 2) as u8 * 100);
        dirs.push(dir);
        hud.load_skin_stack(&format!("skin{}", load % 2 + 1000 * (load / 2)), stack).expect("skin");
        assert!(hud.font_store_count() <= base + 3, "load {load}: {} stores, the HUD had {base} before a skin", hud.font_store_count());
        // the pictures of the skin before are queued for release when it is replaced; a frame of any renderer drains the queue
        if let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(64, 16, RenderConfig::default())) {
            frame_with(&mut r, None);
        }
        if load == 1 {
            first_pictures = Some(osu_render::ui_registry_stats().0);
        }
    }
    assert_eq!(hud.font_store_count(), base + 3);
    let last = osu_render::ui_registry_stats().0;
    assert_eq!(last, first_pictures.expect("load 1"), "the pictures after load 100 are those after load 2");
}

/// A file-skin play and then an Argon play: the cached HUD and playfield let go of the file skin's pictures.
#[test]
fn an_argon_play_after_a_file_skin_play_releases_the_file_skin() {
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are not here");
        return;
    };
    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(64, 16, RenderConfig::default())) else {
        skipped!("no GPU adapter");
        return;
    };
    let mut hud = osu_app::lazer_hud::LazerHud::load(&assets).expect("lazer's HUD");
    let mut field = LazerField::load(&assets).expect("lazer's playfield");
    frame_with(&mut r, None);
    let before = osu_render::ui_registry_stats().0;
    let (_dir, stack) = digit_stack(20, 40);
    hud.load_skin_stack("file", stack).expect("hud skin");
    let (_dir2, stack) = skin_stack(40);
    field.load_skin_stack("file", stack).expect("field skin");
    assert!(hud.has_file_skin() && field.has_file_skin());
    let during = osu_render::ui_registry_stats().0;
    assert!(during > before, "the file skin's pictures are in the registry ({before} -> {during})");
    // the Argon play: attach_lazer_hud / attach_lazer_field let go of them
    hud.clear_file_skin();
    field.clear_file_skin();
    frame_with(&mut r, None);
    assert!(!hud.has_file_skin() && !field.has_file_skin());
    assert_eq!(osu_render::ui_registry_stats().0, before, "the file skin's pictures are freed");
}

/// Three plays in one session, each the way the game shows one (the player loader, the playfield, the results screen), drawn by a real
/// renderer: the GPU's atlas pages after play 3 are the bytes they were after play 2, (the CPU keeps no copy of a page: see osu-render's `the_gpus_mip_levels_are_the_cpus_levels_of_the_whole_page`). The titles
/// alternate, so play 2 has drawn every glyph play 3 draws (a glyph new to the session takes its place in a page, as in the framework).
///
/// lazer: TextureAtlas (a page never gives space back, so a glyph seen again takes none).
#[test]
fn three_plays_keep_the_atlas_pages_flat_after_the_second() {
    use osu_app::lazer_flow::Flow;
    use osu_lazer::player_loader::{LoaderBeatmap, LoaderConfig, LoaderSettings};
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are not here");
        return;
    };
    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(1280, 720, RenderConfig::default())) else {
        skipped!("no GPU adapter");
        return;
    };
    osu_render::release_ui_pixels_after_upload(true);
    let bytes = std::fs::read(crate::common::manifest_dir().join("../../reference/maps/linear.osu")).expect("reference map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let t = map.objects[0].start_time - 400.0;
    let mut flow = Flow::new(Some(assets.clone()));
    let mut field = LazerField::load(&assets).expect("lazer's playfield fonts and textures");
    let mut after = Vec::new();
    for (play, title) in ["Alpha Song", "Beta Tune", "Alpha Song"].into_iter().enumerate() {
        let beatmap = LoaderBeatmap { title: title.into(), artist: "Fixture".into(), difficulty_name: "Standard".into(), mapper: "Fixture".into(), ..Default::default() };
        flow.begin_loader([1280.0, 720.0], &beatmap, &LoaderSettings::default(), LoaderConfig { require_active_window: false, ..Default::default() }, None, 0.0).expect("loader");
        let run = flow.loader.as_mut().expect("loader run");
        for time in (0..=1500).step_by(250) {
            let mut scene = Scene::new();
            run.set_manual_clock(f64::from(time));
            run.frame();
            run.draw(&mut scene);
            r.render(&scene).expect("loader frame");
        }
        flow.loader = None;
        field.begin_play();
        let mut mode = PlayMode::new(Arc::clone(&map));
        mode.frame(t, &InputFrame::default());
        field.update(&mut mode, &FieldView { map: &map, mesh_id_base: 0, t, window: [1280.0, 720.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
        field.end_play();
        flow.begin_results_with([1280.0, 720.0], osu_lazer::results::slice::oracle_score(), Vec::new(), Default::default(), osu_lazer::results::screen::ScreenConfig::default()).expect("results");
        let run = flow.results.as_mut().expect("results run");
        for time in (0..=1500).step_by(250) {
            let mut scene = Scene::new();
            run.set_manual_clock(f64::from(time));
            run.frame();
            run.draw(&mut scene);
            r.render(&scene).expect("results frame");
        }
        flow.results = None;
        r.settle();
        let (pages, own) = r.ui_atlas_counts();
        let gpu = osu_render::gpu_memory().ui_pages;
        let (pictures, registry_bytes) = osu_render::ui_registry_stats();
        println!("ui memory: after play {}: atlas pages {pages}, own textures {own}, gpu ui pages {gpu} bytes, registry pictures {pictures} ({registry_bytes} bytes)", play + 1);
        after.push((pages, own, gpu));
    }
    assert_eq!(after[2], after[1], "play 3 draws nothing play 2 did not, so the pages stay as they were: {after:?}");
}

/// Switching file skins in one session (a play with each, the playfield drawn so its pictures reach the atlas): the pages of a skin
/// that is gone are freed, so the atlas bytes after the last switch back to the first skin are those after the first play.
/// Skins: the folders in `.assets/stable-skins`.
#[test]
fn switching_file_skins_gives_the_old_skins_atlas_pages_back() {
    let Some(assets) = osu_app::skin::asset_dir() else {
        skipped!("lazer's extracted resources are not here");
        return;
    };
    let skins_dir = crate::common::manifest_dir().join("../../.assets/stable-skins");
    let mut names: Vec<_> = std::fs::read_dir(&skins_dir).map(|d| d.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    names.sort();
    if names.len() < 3 {
        skipped!("fewer than three skins in .assets/stable-skins");
        return;
    }
    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(1280, 720, RenderConfig::default())) else {
        skipped!("no GPU adapter");
        return;
    };
    osu_render::release_ui_pixels_after_upload(true);
    let bytes = std::fs::read(crate::common::manifest_dir().join("../../reference/maps/linear.osu")).expect("reference map");
    let map = Arc::new(load_playable(&bytes, &Mods::none()).expect("map"));
    let mut field = LazerField::load(&assets).expect("lazer's playfield fonts and textures");
    let mb = |b: u64| b as f64 / 1048576.0;
    let order = [0usize, 1, 2, 0, 1, 2, 0];
    let mut after = Vec::new();
    for (play, &i) in order.iter().enumerate() {
        let picked = osu_app::legacy::pick(Some(names[i].to_str().expect("utf-8 path"))).expect("pick").expect("a file skin");
        let stack = osu_skin::SkinStack::new(picked.user, picked.fallback);
        field.load_skin_stack(&format!("skin{i}"), stack).expect("skin");
        field.set_skin(SkinKind::Legacy);
        field.begin_play();
        let mut mode = PlayMode::new(Arc::clone(&map));
        for k in 0..8 {
            let t = map.objects[0].start_time - 400.0 + f64::from(k) * 150.0;
            mode.frame(t, &InputFrame::default());
            field.update(&mut mode, &FieldView { map: &map, mesh_id_base: 0, t, window: [1280.0, 720.0], origin: [0.0, 0.0], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
            let mut scene = Scene::new();
            field.draw(&mut scene);
            r.render(&scene).expect("frame");
        }
        r.settle();
        let during = osu_render::gpu_memory().ui_pages;
        field.end_play();
        field.clear_file_skin();
        frame_with(&mut r, None);
        r.settle();
        let g = osu_render::gpu_memory().ui_pages;
        let (pages, own) = r.ui_atlas_counts();
        let (pictures, registry_bytes) = osu_render::ui_registry_stats();
        println!("ui memory: play {} ({}): gpu ui pages {:.1} MB in the play and {:.1} MB after, atlas pages {pages}, own textures {own}, registry pictures {pictures} ({:.1} MB)", play + 1, names[i].file_name().unwrap().to_string_lossy(), mb(during), mb(g), mb(registry_bytes as u64));
        after.push((i, during, g));
    }
    // the last play (skin 0 again) holds what the first play of skin 0 held
    let (first, last) = (after[0].1, after[after.len() - 1].1);
    assert_eq!(last, first, "ui pages in the last play {:?} equal those in the first play: {after:?}", after.last());
    assert_eq!(after[after.len() - 1].2, after[0].2, "ui pages after the last play equal those after the first: {after:?}");
}
