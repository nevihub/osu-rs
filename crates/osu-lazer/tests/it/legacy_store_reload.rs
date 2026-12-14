//! A file skin read again by the same tree replaces the glyph stores of the skin before it: the tree keeps three stores however many
//! skins it reads (the store number is a `u8`), and the score text draws with the skin read last.
//!
//! lazer: Skin.Dispose (a skin's texture and glyph stores go with the skin).

use osu_lazer::hud::legacy::{text::legacy_sprite_text, FolderSkin, LegacyHudSkin};
use osu_render::FontStore;
use osu_ui::Tree;

/// A folder with `score-0..9` pictures `width` pixels wide.
fn digit_skin(width: u32) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("osu-rs-store-reload-{}-{width}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp folder");
    for d in 0..10 {
        image::RgbaImage::from_pixel(width, 16, image::Rgba([200, 90, d as u8, 255])).save(dir.join(format!("score-{d}.png"))).expect("picture");
    }
    dir
}

#[test]
fn score_glyphs_keep_their_individual_texture_scales() {
    let dir = digit_skin(12);
    let save = |name: &str, w, h| image::RgbaImage::from_pixel(w, h, image::Rgba([255; 4])).save(dir.join(name)).unwrap();
    save("score-0@2x.png", 24, 32);
    save("score-5@2x.png", 24, 32);
    save("score-percent.png", 14, 20);
    let mut tree = Tree::new();
    tree.set_fonts(FontStore::new(100.0));
    let root = tree.root();
    let skin = LegacyHudSkin::load(&mut tree, &FolderSkin::new(&dir), "mixed").unwrap();
    let text = legacy_sprite_text(&mut tree, root, &skin.score_font, true);
    tree.set_text(text, "5%");
    tree.flush_text();
    assert_eq!(tree.draw_size(text), osu_ui::v2(26.0, 20.0));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_hundred_skin_loads_keep_three_glyph_stores_and_draw_the_last_skin() {
    let (a, b) = (digit_skin(20), digit_skin(30));
    let mut tree = Tree::new();
    tree.set_fonts(FontStore::new(100.0));
    let root = tree.root();
    for load in 0..100 {
        let (dir, width) = if load % 2 == 0 { (&a, 20.0) } else { (&b, 30.0) };
        let skin = LegacyHudSkin::load(&mut tree, &FolderSkin::new(dir), &format!("skin:{load}")).expect("skin pictures");
        assert_eq!(tree.font_store_count(), 3, "load {load}: the score, combo and score entry stores, no more");
        let text = legacy_sprite_text(&mut tree, root, &skin.score_font, true);
        tree.set_text(text, "55");
        tree.flush_text();
        let drawn = tree.draw_size(text).x;
        assert!((drawn - 2.0 * width).abs() < 0.01, "load {load}: two digits of the skin read last are {} wide, got {drawn}", 2.0 * width);
        tree.remove(text);
    }
    for dir in [a, b] {
        let _ = std::fs::remove_dir_all(dir);
    }
}
