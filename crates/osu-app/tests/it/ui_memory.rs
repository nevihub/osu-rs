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
use std::path::Path;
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
    let bytes = std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/linear.osu")).expect("reference map");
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
