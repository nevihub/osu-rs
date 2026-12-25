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
fn judgement_particles_belong_to_the_skin_that_supplied_the_digits() {
    use osu_lazer::{hud::legacy::FolderSkinStack, legacy::LegacyFieldSkin};

    let user = digit_skin(13);
    let classic = digit_skin(14);
    let image = image::RgbaImage::from_pixel(16, 16, image::Rgba([255u8; 4]));
    for name in ["hit100-0", "hit100", "hit50"] {
        image.save(user.join(format!("{name}.png"))).unwrap();
    }
    for name in ["particle100", "particle50", "hit300", "particle300"] {
        image.save(classic.join(format!("{name}.png"))).unwrap();
    }
    let mut tree = Tree::new();
    tree.set_fonts(FontStore::new(100.0));
    let src = FolderSkinStack::new(&[user.clone(), classic.clone()]);
    let skin = LegacyFieldSkin::load(&mut tree, &src, "user").unwrap();
    for result in ["Ok", "Meh"] {
        assert!(skin.judgement(result).unwrap().particle.is_none(), "{result}");
    }
    assert!(skin.judgement("Great").unwrap().particle.is_some());
    std::fs::remove_dir_all(user).unwrap();
    std::fs::remove_dir_all(classic).unwrap();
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

#[test]
fn slider_points_stop_only_the_matching_miss_after_their_own_layer() {
    use osu_lazer::{hud::legacy::FolderSkinStack, legacy::LegacyFieldSkin};

    let dirs = [digit_skin(15), digit_skin(16), digit_skin(17)];
    let picture = |i: usize, name: &str| image::RgbaImage::from_pixel(16, 16, image::Rgba([255u8; 4])).save(dirs[i].join(format!("{name}.png"))).unwrap();
    for (dir, version) in dirs.iter().zip(["2.0", "1.0", "2.7"]) {
        std::fs::write(dir.join("skin.ini"), format!("[General]\nVersion: {version}\n")).unwrap();
    }
    picture(0, "sliderpoint10");
    picture(1, "sliderpoint30");
    picture(2, "slidertickmiss");
    picture(2, "sliderendmiss");
    let load = || {
        let mut tree = Tree::new();
        tree.set_fonts(FontStore::new(100.0));
        LegacyFieldSkin::load(&mut tree, &FolderSkinStack::new(&dirs), "mixed").unwrap()
    };
    let skin = load();
    assert!(skin.slider_point_30.is_some() && skin.slider_point_10.is_none());
    assert!(skin.judgement("LargeTickMiss").is_none());
    assert!(skin.judgement("IgnoreMiss").is_some());
    picture(1, "sliderpoint10");
    picture(1, "slidertickmiss-0");
    picture(1, "slidertickmiss-1");
    let skin = load();
    assert!(skin.slider_point_10.is_some());
    assert_eq!(skin.judgement("LargeTickMiss").unwrap().frames.len(), 2);
    assert!(skin.judgement("IgnoreMiss").is_none());
    for dir in dirs {
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn only_hit_circle_digits_are_cropped_to_320_units() {
    use osu_lazer::legacy::LegacyFieldSkin;

    let dir = digit_skin(18);
    let save = |name: &str, w, h| image::RgbaImage::from_pixel(w, h, image::Rgba([255; 4])).save(dir.join(name)).unwrap();
    save("default-0.png", 400, 350);
    save("default-1@2x.png", 700, 100);
    save("default-2.png", 320, 40);
    save("score-0.png", 400, 350);
    let mut tree = Tree::new();
    tree.set_fonts(FontStore::new(100.0));
    let root = tree.root();
    let src = FolderSkin::new(&dir);
    let hud = LegacyHudSkin::load(&mut tree, &src, "big").unwrap();
    let field = LegacyFieldSkin::load(&mut tree, &src, "big").unwrap();
    std::fs::remove_dir_all(dir).unwrap();
    let mut size = |font, digit: &str| {
        let text = legacy_sprite_text(&mut tree, root, font, false);
        tree.set_text(text, digit);
        tree.flush_text();
        tree.draw_size(text)
    };
    let numbers = field.number_font.as_ref().unwrap();
    assert_eq!(size(numbers, "0"), osu_ui::v2(320.0, 320.0));
    assert_eq!(size(numbers, "1"), osu_ui::v2(320.0, 50.0));
    assert_eq!(size(numbers, "2"), osu_ui::v2(320.0, 40.0));
    assert_eq!(size(&hud.score_font, "0"), osu_ui::v2(400.0, 350.0), "`MaxSizePerGlyph` is the hit circle text's own");
}

/// Hidden through the whole playfield: both spinner styles of a file skin lose their approach circle, also with "Only fade approach circles".
#[test]
fn hidden_hides_the_approach_circle_of_file_skin_spinners() {
    use osu_lazer::argon::{visibility::VisibilityMods, SkinKind};
    use osu_lazer::playfield::capture::{assets, root, set_user_skin_dir, Capture};

    if !assets().join("Fonts.Torus.Torus-Regular.bin").exists() || !root().join(".assets/lazer-classic/hitcircle@2x.png").exists()
        || !root().join("reference/maps/spinner_heavy.osu").exists() || !root().join("reference/golden/spinner_heavy.NM.autoplay.json").exists()
    {
        skipped!("missing lazer assets or the spinner_heavy map");
        return;
    }
    let bytes = std::fs::read(root().join("reference/maps/spinner_heavy.osu")).unwrap();
    let map = osu_core::load_playable(&bytes, &osu_core::Mods::default()).unwrap();
    let spinner = map.objects.iter().find(|o| matches!(o.kind, osu_core::HitObjectKind::Spinner(_))).expect("a spinner");
    let at = spinner.start_time + 200.0;
    for style in ["spinner-background", "spinner-top"] {
        let dir = std::env::temp_dir().join(format!("osu-rs-hd-spinner-{}-{style}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in [style, "spinner-approachcircle"] {
            image::RgbaImage::from_pixel(16, 16, image::Rgba([255u8; 4])).save(dir.join(format!("{name}.png"))).unwrap();
        }
        for (hidden, only, want) in [(false, false, 1.0), (true, false, 0.0), (true, true, 0.0)] {
            set_user_skin_dir(Some(dir.clone()));
            let mut cap = Capture::with_skin("spinner_heavy", 1920, 1080, SkinKind::Legacy);
            set_user_skin_dir(None);
            cap.playfield.set_visibility(VisibilityMods { hidden, only_fade_approach_circles: only, increase_first_object_visibility: true, ..Default::default() });
            cap.advance_to(at);
            let mut todo = vec![cap.tree.root()];
            let mut alphas = Vec::new();
            while let Some(n) = todo.pop() {
                let node = cap.tree.node(n);
                todo.extend(node.children.iter().copied());
                if node.sprite.as_ref().and_then(|s| s.texture.as_ref()).is_some_and(|t| t.name() == "spinner-approachcircle") {
                    alphas.push(node.alpha);
                }
            }
            assert_eq!(alphas, [want], "{style}, hidden {hidden}, only approach circles {only}");
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
