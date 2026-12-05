//! Draws a small `osu-ui` tree (text, textured sprites, masking, edge effects, gradients, shear) offscreen through `osu-render` and saves
//! the picture. Run: `cargo run --release -p osu-ui --example shot_tree -- out.png`. Needs `.assets/lazer` and a GPU adapter.

use osu_render::{FontStore, RenderConfig, Renderer, Scene};
use osu_ui::*;

fn main() {
    let out = std::env::args().nth(1).unwrap_or_else(|| "shot_tree.png".to_string());
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    let mut fonts = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        fonts.add_font_files(&dir, &format!("Fonts.Torus.Torus-{w}")).expect("lazer fonts in .assets/lazer");
    }
    let mut textures = TextureStore::new(&dir, "resources", 2.0);

    let mut tree = Tree::new();
    tree.set_fonts(fonts);
    let root = tree.root();
    tree.set_size(root, v2(800.0, 600.0));

    let bg = tree.add(root, Kind::Box);
    tree.set_relative_size_axes(bg, Axes::BOTH);
    tree.set_width(bg, 1.0);
    tree.set_height(bg, 1.0);
    tree.set_colour(bg, ColourInfo::gradient_vertical(SrgbColour(Color4::new(0.12, 0.1, 0.25, 1.0)), SrgbColour(Color4::new(0.02, 0.02, 0.06, 1.0))));

    // a rounded, bordered, shadowed panel with text clipped to it
    let panel = tree.add(root, Kind::Container);
    tree.set_position(panel, v2(40.0, 40.0));
    tree.set_size(panel, v2(360.0, 200.0));
    tree.set_masking(panel, true);
    tree.set_corner_radius(panel, 24.0);
    tree.set_border_thickness(panel, 4.0);
    tree.set_border_colour(panel, ColourInfo::from_color4(Color4::new(1.0, 0.4, 0.7, 1.0)));
    tree.set_edge_effect(
        panel,
        EdgeEffect { kind: EdgeEffectType::Shadow, radius: 20.0, roundness: 0.0, offset: v2(0.0, 8.0), colour: Color4::new(0.0, 0.0, 0.0, 0.6), hollow: false },
    );
    let fill = tree.add(panel, Kind::Box);
    tree.set_relative_size_axes(fill, Axes::BOTH);
    tree.set_width(fill, 1.0);
    tree.set_height(fill, 1.0);
    tree.set_colour(fill, ColourInfo::from_color4(Color4::new(0.2, 0.25, 0.5, 1.0)));
    for (i, (s, size, weight)) in
        [("osu!lazer in Rust", 36.0, FontWeight::Bold), ("The quick brown fox jumps over the lazy dog", 18.0, FontWeight::Regular), ("AVATAR To We WAVE 0123456789", 22.0, FontWeight::SemiBold)]
            .into_iter()
            .enumerate()
    {
        let t = tree.add(panel, Kind::Text);
        tree.set_position(t, v2(16.0, 14.0 + i as f32 * 50.0));
        tree.set_font(t, OsuFont::get_font(Typeface::Torus, size, weight, false, false));
        tree.set_text(t, s);
        tree.set_shadow(t, i == 0);
    }
    let long = tree.add(panel, Kind::Text);
    tree.set_position(long, v2(16.0, 160.0));
    tree.set_font(long, OsuFont::get_font(Typeface::Torus, 24.0, FontWeight::Regular, false, false));
    tree.set_text(long, "Clipped by the panel: this text runs far past the right edge of it");

    // sprites: natural size, rotated, additive, gradient
    let disc = textures.get("Gameplay/osu/disc").expect("disc");
    let approach = textures.get("Gameplay/osu/approachcircle").expect("approach circle");
    let cursor = textures.get("Cursor/menu-cursor").expect("cursor");
    let a = tree.add(root, Kind::Sprite);
    tree.set_texture(a, Some(disc));
    tree.set_position(a, v2(440.0, 40.0));
    tree.set_colour(a, ColourInfo::gradient_horizontal(SrgbColour(Color4::new(1.0, 0.8, 0.2, 1.0)), SrgbColour(Color4::new(0.2, 0.8, 1.0, 1.0))));
    let b = tree.add(root, Kind::Sprite);
    tree.set_texture(b, Some(approach));
    tree.set_position(b, v2(600.0, 160.0));
    tree.set_origin(b, Anchor::CENTRE);
    tree.set_rotation(b, 20.0);
    tree.set_blending(b, BlendingParameters::ADDITIVE);
    let c = tree.add(root, Kind::Sprite);
    tree.set_texture(c, Some(cursor));
    tree.set_position(c, v2(700.0, 60.0));
    tree.set_shear(c, v2(0.3, 0.0));

    // text: rotated, sheared, gradient, fixed width digits, a glow container
    let r = tree.add(root, Kind::Text);
    tree.set_position(r, v2(60.0, 330.0));
    tree.set_font(r, OsuFont::get_font(Typeface::Torus, 40.0, FontWeight::Bold, false, false));
    tree.set_text(r, "Rotated -10");
    tree.set_rotation(r, -10.0);
    tree.set_colour(r, ColourInfo::gradient_horizontal(SrgbColour(Color4::new(1.0, 0.3, 0.3, 1.0)), SrgbColour(Color4::new(1.0, 1.0, 0.3, 1.0))));
    let s = tree.add(root, Kind::Text);
    tree.set_position(s, v2(60.0, 410.0));
    tree.set_font(s, OsuFont::get_font(Typeface::Venera, 30.0, FontWeight::Bold, false, false));
    tree.set_text(s, "SCORE 1234567");
    tree.set_shear(s, v2(0.25, 0.0));
    tree.set_shadow(s, true);
    let glow = tree.add(root, Kind::Container);
    tree.set_position(glow, v2(440.0, 340.0));
    tree.set_size(glow, v2(300.0, 120.0));
    tree.set_masking(glow, true);
    tree.set_corner_radius(glow, 30.0);
    tree.set_corner_exponent(glow, 5.0);
    tree.set_edge_effect(
        glow,
        EdgeEffect { kind: EdgeEffectType::Glow, radius: 16.0, roundness: 0.0, offset: Vec2::ZERO, colour: Color4::new(0.3, 0.9, 0.5, 0.8), hollow: false },
    );
    let gb = tree.add(glow, Kind::Box);
    tree.set_relative_size_axes(gb, Axes::BOTH);
    tree.set_width(gb, 1.0);
    tree.set_height(gb, 1.0);
    tree.set_colour(gb, ColourInfo::from_color4(Color4::new(0.1, 0.3, 0.2, 1.0)));
    let gt = tree.add(glow, Kind::Text);
    tree.set_anchor(gt, Anchor::CENTRE);
    tree.set_origin(gt, Anchor::CENTRE);
    tree.set_font(gt, OsuFont::get_font(Typeface::Torus, 28.0, FontWeight::SemiBold, false, false));
    tree.set_text(gt, "Glow + exponent 5");

    tree.update();
    let mut scene = Scene::new();
    Emitter::new().emit(&tree, &mut scene, EmitOptions { strict: true });

    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let mut renderer = pollster::block_on(Renderer::new_offscreen(800, 600, cfg)).expect("no usable GPU adapter");
    renderer.render(&scene).expect("render");
    let img = renderer.read_pixels().expect("read pixels");
    img.save(&out).expect("save png");
    println!("{} scene commands, saved {out}", scene.len());
}
