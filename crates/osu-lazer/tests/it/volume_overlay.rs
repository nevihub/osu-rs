//! The volume overlay (`osu_lazer::volume`) run headless: its layout numbers from the source, its show and hide timings, the number a
//! meter displays, the pointer, and two identical runs. Skips (and says so) without `.assets/lazer`.
//!
//! shortcut: no oracle compare (no oracle fixture shows the overlay: the song select fixture only holds it hidden as a dependency); the
//! numbers are the source's (see the module).

use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::volume::{MeterKind, VolumeAction, VolumeEvent, VolumeGlyphs, VolumeOverlay};
use osu_ui::*;

struct Rig {
    tree: Tree,
    input: InputManager,
    ov: VolumeOverlay,
    t: f64,
}

fn rig() -> Option<Rig> {
    let assets = crate::common::manifest_dir().join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let root = tree.root();
    tree.set_size(root, v2(1920.0, 1080.0));
    let mut input = InputManager::new();
    let ov = VolumeOverlay::new(&mut tree, &mut input, root, VolumeGlyphs::load(&assets), [1.0, 0.8, 0.5, 0.25], 0.0);
    Some(Rig { tree, input, ov, t: 0.0 })
}

impl Rig {
    fn step(&mut self, dt: f64, inputs: &[Input]) {
        self.t += dt;
        self.tree.set_clock_time(ClockId(0), self.t);
        self.input.update(&mut self.tree, self.t, inputs);
        self.ov.update(&mut self.tree, &mut self.input, self.t);
        self.tree.update();
    }

    fn run(&mut self, ms: f64) {
        let mut left = ms;
        while left > 0.0 {
            self.step(10.0, &[]);
            left -= 10.0;
        }
    }

    fn text(&self, k: MeterKind) -> String {
        self.tree.node(self.ov.meter_text(k)).text.as_ref().map(|t| t.text.clone()).unwrap_or_default()
    }

    fn alpha(&self) -> f32 {
        self.tree.node(self.ov.root()).alpha
    }
}

#[test]
fn the_overlay_is_hidden_until_a_volume_key() {
    let Some(mut r) = rig() else { return };
    r.run(100.0);
    assert!(!r.ov.is_visible());
    assert_eq!(r.alpha(), 0.0);
    // the first Alt+Up only shows it
    assert!(r.ov.adjust(VolumeAction::IncreaseVolume, 1.0, false, r.t));
    r.run(60.0);
    assert!(r.ov.is_visible());
    // FadeIn(100): 60 ms of linear
    assert!((r.alpha() - 0.6).abs() < 0.11, "alpha {}", r.alpha());
    r.run(100.0);
    assert_eq!(r.alpha(), 1.0);
    assert_eq!(r.ov.selected(), Some(MeterKind::Master));
    // the number runs up from 0 over 400 ms (OutQuint) from the load: 99 at 260 ms, MAX (at least 0.995) a little later
    assert_eq!(r.text(MeterKind::Master), "99");
    r.run(100.0);
    // the master meter was at 1.0: the display ran up to MAX
    assert_eq!(r.text(MeterKind::Master), "MAX");
    assert_eq!(r.text(MeterKind::Music), "80");
    assert_eq!(r.text(MeterKind::Effect), "50");
    assert_eq!(r.text(MeterKind::Hitsound), "25");
}

#[test]
fn the_meters_sit_where_the_source_puts_them() {
    let Some(mut r) = rig() else { return };
    r.ov.adjust(VolumeAction::IncreaseVolume, 1.0, false, r.t);
    r.run(200.0);
    let rect = |tree: &Tree, n: NodeId| tree.screen_space_draw_quad(n).aabb_float();
    // the overlay is 300 wide (the gradient) and as tall as the screen
    let root = rect(&r.tree, r.ov.root());
    assert!((root.w - 300.0).abs() < 0.5, "overlay width {}", root.w);
    assert!((root.h - 1080.0).abs() < 0.5);
    // the four meters (140, 100, 100, 100 high) with 10 between them are centred vertically: 470 high, from 305
    let tops: Vec<f32> = [MeterKind::Master, MeterKind::Music, MeterKind::Effect, MeterKind::Hitsound].iter().map(|k| rect(&r.tree, r.ov.meter_root(*k)).y).collect();
    // (the selected master meter is scaled by 1.04 and the flow lays out with the scaled size, so only the gaps are exact)
    assert!((tops[2] - tops[1] - 110.0).abs() < 0.01, "music to effect {}", tops[2] - tops[1]);
    assert!((tops[3] - tops[2] - 110.0).abs() < 0.01, "effect to hitsound {}", tops[3] - tops[2]);
    let total = tops[3] + 100.0 - tops[0];
    assert!((total - (140.0 * 1.04 + 10.0 + 100.0 + 10.0 + 100.0 + 10.0 + 100.0)).abs() < 3.0, "flow height {total}");
    // the left margin of 10
    assert!((rect(&r.tree, r.ov.meter_root(MeterKind::Music)).x - 10.0).abs() < 0.5);
}

#[test]
fn it_hides_a_second_after_the_last_change_and_the_keys_change_the_selected_meter() {
    let Some(mut r) = rig() else { return };
    // the pointer starts at (0, 0), over the overlay, which does not hide while it is hovered
    r.step(10.0, &[Input::MouseMove(v2(1000.0, 500.0))]);
    r.ov.adjust(VolumeAction::IncreaseVolume, 1.0, false, r.t);
    r.run(500.0);
    // Alt+Right selects the music meter, Alt+Down lowers it by a hundredth
    assert!(r.ov.adjust(VolumeAction::NextVolumeMeter, 1.0, false, r.t));
    assert_eq!(r.ov.selected(), Some(MeterKind::Music));
    assert!(r.ov.adjust(VolumeAction::DecreaseVolume, 1.0, false, r.t));
    assert!((r.ov.value(MeterKind::Music) - 0.79).abs() < 1e-9);
    let events = r.ov.take_events();
    assert!(events.contains(&VolumeEvent::Value(MeterKind::Music, 0.79)));
    // the change restarts the delay: still visible 900 ms later, hidden after 1000 and 100 of fade
    r.run(900.0);
    assert!(r.ov.is_visible());
    r.run(250.0);
    assert!(!r.ov.is_visible());
    assert_eq!(r.alpha(), 0.0);
}

#[test]
fn the_pointer_over_a_meter_selects_it_and_a_scroll_over_it_adjusts_it() {
    let Some(mut r) = rig() else { return };
    r.ov.adjust(VolumeAction::IncreaseVolume, 1.0, false, r.t);
    r.run(300.0);
    let music = r.tree.screen_space_draw_quad(r.ov.meter_root(MeterKind::Music)).aabb_float();
    let p = v2(music.x + 50.0, music.y + 50.0);
    r.step(10.0, &[Input::MouseMove(p)]);
    r.step(10.0, &[]);
    assert_eq!(r.ov.selected(), Some(MeterKind::Music));
    r.step(10.0, &[Input::Scroll { delta: v2(0.0, -2.0), precise: false }]);
    // -2: two hundredths down
    assert!((r.ov.value(MeterKind::Music) - 0.78).abs() < 1e-9, "{}", r.ov.value(MeterKind::Music));
    // hovered: it does not hide
    r.run(3000.0);
    assert!(r.ov.is_visible());
}

// lazer: MuteButton.cs MuteButton.OnHover, OnHoverLost (`TransformTo(nameof(BorderColour), ..., 500, Easing.OutQuint)`)
#[test]
fn the_mute_buttons_ring_eases_to_pink_and_back() {
    let Some(mut r) = rig() else { return };
    r.step(10.0, &[Input::MouseMove(v2(1000.0, 500.0))]);
    r.ov.adjust(VolumeAction::IncreaseVolume, 1.0, false, r.t);
    r.run(300.0);
    let ring = r.ov.mute_border();
    let green = |r: &Rig| r.tree.node(ring).border_colour().tl.0.g;
    let (grey, pink) = (green(&r), osu_lazer::colour::from_hex("ff99cc").g);
    let at = r.tree.screen_space_draw_quad(ring).aabb_float();
    for (pointer, from, to) in [(v2(at.x + at.w / 2.0, at.y + at.h / 2.0), grey, pink), (v2(1000.0, 500.0), pink, grey)] {
        r.step(10.0, &[Input::MouseMove(pointer)]);
        assert!((green(&r) - from).abs() < 1e-3, "it starts from {from}: {}", green(&r));
        r.run(100.0);
        // OutQuint at a fifth of 500 ms, interpolated in linear light
        let linear = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
        let expected = linear(from) + (1.0 - 0.8f32.powi(5)) * (linear(to) - linear(from));
        assert!((linear(green(&r)) - expected).abs() < 2e-3, "{} for {expected}", linear(green(&r)));
        r.run(400.0);
        assert!((green(&r) - to).abs() < 1e-3, "it ends at {to}: {}", green(&r));
    }
}

#[test]
fn two_runs_give_the_same_picture() {
    let run = || {
        let mut r = rig()?;
        r.ov.adjust(VolumeAction::IncreaseVolume, 1.0, false, r.t);
        r.run(250.0);
        r.ov.adjust(VolumeAction::ToggleMute, 1.0, false, r.t);
        r.run(300.0);
        let mut scene = osu_render::Scene::new();
        let mut emitter = Emitter::new();
        emitter.emit(&r.tree, &mut scene, EmitOptions::default());
        let mut lines = Vec::new();
        osu_ui::dump::dump(&r.tree, r.tree.root(), &mut lines);
        Some(format!("{} shapes
{}", scene.len(), lines.join("
")))
    };
    let (Some(a), Some(b)) = (run(), run()) else { return };
    assert!(!a.is_empty());
    assert_eq!(a, b);
}
