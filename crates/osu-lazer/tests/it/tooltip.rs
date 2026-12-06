//! `OsuTooltipContainer` against the framework's numbers (no oracle target hovers a tooltip yet): the 220 ms appear delay that is recorded
//! in ten equal steps, the fade in (300 ms OutQuint), the position next to the pointer, the delayed fade out (150 ms, then 300 ms), and
//! the footer's mod tooltips following the footer's hue.
//!
//! framework: TooltipContainer.handlePotentialTarget (10 positions per delay, shown once `lastRecorded - first >= delay - interval`)
//! lazer: OsuTooltipContainer.OsuTooltip.PopIn / PopOut / Move

use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::tooltip::{interpolate_vec2, OsuTooltipContainer};
use osu_ui::*;
use std::path::PathBuf;

struct Rig {
    tree: Tree,
    input: InputManager,
    tooltips: OsuTooltipContainer,
    target: NodeId,
}

fn rig() -> Option<Rig> {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let root = tree.root();
    tree.set_size(root, v2(1366.0, 768.0));
    let target = tree.add(root, Kind::Container);
    tree.set_position(target, v2(100.0, 50.0));
    tree.set_size(target, v2(300.0, 200.0));
    tree.set_tooltip_text(target, "Hello tooltip");
    let tooltips = OsuTooltipContainer::new(&mut tree, root, None);
    Some(Rig { tree, input: InputManager::new(), tooltips, target })
}

impl Rig {
    fn step(&mut self, t: f64, inputs: &[Input]) {
        self.tree.set_clock_time(ClockId(0), t);
        self.input.update(&mut self.tree, t, inputs);
        self.tooltips.update(&mut self.tree, &self.input, t);
        self.tree.update();
    }

    fn alpha(&self) -> f32 {
        self.tree.node(self.tooltips.current_node()).alpha
    }
}

#[test]
fn appears_after_the_delay_and_fades_in() {
    let Some(mut r) = rig() else { return };
    r.step(0.0, &[]);
    // the pointer enters the target at t = 1 ms and stays
    r.step(1.0, &[Input::MouseMove(v2(200.0, 100.0))]);
    let mut shown_at = None;
    for t in 2..400 {
        r.step(t as f64, &[]);
        if shown_at.is_none() && r.tooltips.displayed().is_some() {
            shown_at = Some(t as f64);
        }
    }
    // positions are recorded every 22 ms of the container's clock (`lastRecordedPositionTime` starts at 0, the list is cleared when the
    // candidate appears at t = 1); shown once the last one is 198 ms after the first (`delay - interval`): at t = 22 + 198
    assert_eq!(shown_at, Some(220.0));
    // fade in: FadeIn(300, OutQuint) from the frame it was shown
    let mut r = rig().unwrap();
    r.step(0.0, &[]);
    r.step(1.0, &[Input::MouseMove(v2(200.0, 100.0))]);
    for t in 2..=220 {
        r.step(t as f64, &[]);
    }
    assert_eq!(r.tooltips.displayed(), Some(r.target));
    assert_eq!(r.alpha(), 0.0);
    r.step(220.0 + 150.0, &[]);
    // OutQuint(0.5) = 1 - 0.5^5; the appear check keeps running while the pointer stays
    assert!((r.alpha() - 0.96875).abs() < 1e-4, "alpha {}", r.alpha());
    r.step(220.0 + 300.0, &[]);
    assert_eq!(r.alpha(), 1.0);
}

#[test]
fn does_not_appear_while_the_pointer_keeps_moving() {
    let Some(mut r) = rig() else { return };
    r.step(0.0, &[]);
    // the positions the 22 ms recording sees are 30 px apart: never inside the 20 px circle for the delay
    for i in 0..40 {
        let x = 120.0 + (i % 3) as f32 * 30.0;
        r.step(1.0 + i as f64 * 11.0, &[Input::MouseMove(v2(x, 100.0))]);
    }
    assert_eq!(r.tooltips.displayed(), None);
    assert_eq!(r.alpha(), 0.0);
}

#[test]
fn sits_at_the_south_east_of_the_pointer_and_fades_out_after_a_delay() {
    let Some(mut r) = rig() else { return };
    r.step(0.0, &[]);
    r.step(1.0, &[Input::MouseMove(v2(200.0, 100.0))]);
    for t in 2..=220 {
        r.step(t as f64, &[]);
    }
    // computeMouseTooltipPosition without a cursor container: radius 14, the 45 degree point of the circle
    let d = 14.0f32 / 2f32.sqrt();
    let p = r.tree.node(r.tooltips.current_node()).position;
    assert!((p.x - (200.0 + d)).abs() < 1e-3 && (p.y - (100.0 + d)).abs() < 1e-3, "{p:?}");
    // the tooltip has the text's size plus the 5 px margin on each side (laid out by the next frame)
    r.step(221.0, &[]);
    let size = r.tree.draw_size(r.tooltips.current_node());
    assert!(size.x > 10.0 && size.y > 10.0, "{size:?}");
    for t in 222..=600 {
        r.step(t as f64, &[]);
    }
    assert_eq!(r.alpha(), 1.0);
    // the pointer leaves: `Hide` runs at once, the fade out starts 150 ms later and lasts 300 ms
    r.step(601.0, &[Input::MouseMove(v2(900.0, 600.0))]);
    assert_eq!(r.tooltips.displayed(), None);
    r.step(601.0 + 149.0, &[]);
    assert_eq!(r.alpha(), 1.0);
    r.step(601.0 + 150.0 + 150.0, &[]);
    assert!((r.alpha() - 0.03125).abs() < 1e-4, "alpha {}", r.alpha());
    r.step(601.0 + 450.0, &[]);
    assert_eq!(r.alpha(), 0.0);
}

#[test]
fn follows_the_pointer_with_the_lag_of_osu_tooltip_move() {
    // Interpolation.ValueAt(Time.Elapsed, Position, pos, 0, 120, Easing.OutQuint)
    let p = interpolate_vec2(12.0, v2(0.0, 0.0), v2(100.0, 50.0), 0.0, 120.0, Easing::OutQuint);
    // OutQuint(0.1) = 1 - 0.9^5
    let t = 1.0 - 0.9f32.powi(5);
    assert!((p.x - 100.0 * t).abs() < 1e-3 && (p.y - 50.0 * t).abs() < 1e-3, "{p:?}");
    // no time passed: stays
    assert_eq!(interpolate_vec2(0.0, v2(3.0, 4.0), v2(100.0, 50.0), 0.0, 120.0, Easing::OutQuint), v2(3.0, 4.0));
}

// ---- the song select's footer ----

use osu_lazer::song_select::footer_slice::{parse_mods, ORACLE_MAP};
use osu_lazer::song_select::host::SongSelectHost;
use osu_lazer::song_select::theme::OverlayColourProvider;

fn find_type(tree: &Tree, from: NodeId, type_name: &str) -> Option<NodeId> {
    if tree.node(from).type_name == Some(type_name) {
        return Some(from);
    }
    tree.node(from).children.iter().find_map(|&c| find_type(tree, c, type_name))
}

fn first_box(tree: &Tree, from: NodeId) -> Option<NodeId> {
    if tree.node(from).kind == Kind::Box {
        return Some(from);
    }
    tree.node(from).children.iter().find_map(|&c| first_box(tree, c))
}

fn host() -> Option<SongSelectHost> {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(SongSelectHost::new(osu_lazer::results::slice::load_results_fonts(&assets), &assets, [1366.0, 768.0], Vec::new()))
}

/// Runs frames of 4 ms for `ms` from `*t`.
fn run(h: &mut SongSelectHost, t: &mut f64, ms: f64) {
    let until = *t + ms;
    while *t < until {
        h.frame(*t);
        *t += 4.0;
    }
}

fn hover(h: &mut SongSelectHost, node: NodeId) {
    let q = h.tree.screen_space_draw_quad(node);
    h.mouse_move((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
}

fn tooltip_background(h: &SongSelectHost) -> ColourInfo {
    let tip = h.tooltips.current_node();
    h.tree.node(h.tree.node(tip).children[0]).colour
}

/// Hovers `node` until its tooltip shows (the pointer first leaves to a corner so that the target changes).
fn show_tooltip_of(h: &mut SongSelectHost, t: &mut f64, node: NodeId) {
    hover(h, node);
    run(h, t, 600.0);
    assert_eq!(h.tooltips.displayed(), Some(node));
    assert_eq!(h.tree.node(h.tooltips.current_node()).alpha, 1.0);
}

fn tooltip_kind(h: &SongSelectHost) -> Option<&'static str> {
    h.tree.node(h.tooltips.current_node()).type_name
}

/// lazer keeps the custom tooltip it built while the next target has the same tooltip class (`proposedTooltip.GetType() ==
/// CurrentTooltip.GetType()`), and builds a new one, from the provider's hue of that moment, when the class changes. The footer's provider
/// is blue at the start, green while the mod select is open (`ScreenFooter.updateColourScheme`) and aquamarine after it.
#[test]
fn footer_overflow_tooltip_follows_the_footer_hue() {
    let Some(mut h) = host() else { return };
    // six mods overflow the display; Relax is unranked, so the unranked badge (a plain text tooltip) is there too
    let mods = parse_mods("NF+HD+HR+FL+DT+RX");
    h.set_footer_mods(&mods, ORACLE_MAP);
    let mut t = 0.0;
    run(&mut h, &mut t, 2000.0);
    let overflow = find_type(&h.tree, h.tree.root(), "ModCountText").expect("the overflow text");
    let badge = find_type(&h.tree, h.tree.root(), "UnrankedBadge").expect("the unranked badge");
    assert!(h.tree.node(overflow).alpha > 0.99, "six mods overflow the display");
    let bg = |p: OverlayColourProvider| ColourInfo::from_color4(p.background5());

    show_tooltip_of(&mut h, &mut t, overflow);
    assert_eq!(tooltip_kind(&h), Some("ModOverflowTooltip"));
    assert_eq!(tooltip_background(&h), bg(OverlayColourProvider::BLUE));
    // the badge's tooltip is the default one: the overflow tooltip is gone
    show_tooltip_of(&mut h, &mut t, badge);
    assert_eq!(tooltip_kind(&h), Some("OsuTooltip"));
    // the mod select opens: the footer takes its green; a tooltip built now has it
    h.open_mods(&mods, ORACLE_MAP);
    run(&mut h, &mut t, 1500.0);
    show_tooltip_of(&mut h, &mut t, overflow);
    assert_eq!(tooltip_kind(&h), Some("ModOverflowTooltip"));
    assert_eq!(tooltip_background(&h), bg(osu_lazer::mod_select::overlay::GREEN));
    show_tooltip_of(&mut h, &mut t, badge);
    // closing it takes the footer to aquamarine
    h.close_mods();
    run(&mut h, &mut t, 2500.0);
    show_tooltip_of(&mut h, &mut t, overflow);
    assert_eq!(tooltip_background(&h), bg(OverlayColourProvider::AQUAMARINE));
}

#[test]
fn footer_mod_icon_and_unranked_badge_have_tooltips() {
    let Some(mut h) = host() else { return };
    let mods = parse_mods("HR+RX");
    h.set_footer_mods(&mods, ORACLE_MAP);
    let mut t = 0.0;
    run(&mut h, &mut t, 2000.0);
    let badge = find_type(&h.tree, h.tree.root(), "UnrankedBadge").expect("the unranked badge");
    show_tooltip_of(&mut h, &mut t, badge);
    assert_eq!(tooltip_kind(&h), Some("OsuTooltip"));
    // the icons overlap: the front one gets the pointer
    let icon = find_type(&h.tree, h.tree.root(), "ModIcon").expect("a mod icon");
    hover(&mut h, icon);
    run(&mut h, &mut t, 600.0);
    let shown = h.tooltips.displayed().expect("a tooltip");
    assert_eq!(h.tree.node(shown).type_name, Some("ModIcon"));
    assert_eq!(tooltip_kind(&h), Some("ModTooltip"));
    let blue = ColourInfo::from_color4(OverlayColourProvider::BLUE.background6());
    assert_eq!(tooltip_background(&h), blue);
    // a ModTooltip built while the mod select is open is green
    show_tooltip_of(&mut h, &mut t, badge);
    h.open_mods(&mods, ORACLE_MAP);
    run(&mut h, &mut t, 1500.0);
    hover(&mut h, icon);
    run(&mut h, &mut t, 600.0);
    assert_eq!(tooltip_kind(&h), Some("ModTooltip"));
    assert_eq!(tooltip_background(&h), ColourInfo::from_color4(osu_lazer::mod_select::overlay::GREEN.background6()));
}

#[test]
fn options_button_is_tinted_while_its_popover_is_open() {
    let Some(mut h) = host() else { return };
    let mut t = 0.0;
    run(&mut h, &mut t, 2000.0);
    let button = find_type(&h.tree, h.tree.root(), "FooterButtonOptions").expect("the options button");
    let background = |h: &SongSelectHost| h.tree.node(first_box(&h.tree, button).expect("the background box")).colour;
    let before = background(&h);
    // a click on the button opens its popover (`FooterButtonOptions.Action` -> `ShowPopover`); the footer follows `OverlayState`
    h.set_options_beatmap(Some(osu_lazer::song_select::options_popover::OptionsBeatmap {
        set_text: "Artist - Title (Mapper)".into(),
        difficulty_name: "Insane".into(),
        online_id: 1,
        played: false,
        can_hide: false,
    }));
    hover(&mut h, button);
    run(&mut h, &mut t, 100.0);
    h.mouse_button(osu_ui::MouseButton::Left, true);
    h.mouse_button(osu_ui::MouseButton::Left, false);
    // the pointer leaves the button (a hovered button is lighter); the popover stays
    h.mouse_move(5.0, 5.0);
    run(&mut h, &mut t, 600.0);
    assert!(h.options_open());
    assert!(h.footer.options_popover_visible());
    let tinted = background(&h);
    assert_ne!(tinted, before);
    // `UpdateDisplay` with `OverlayState == Visible`: the background takes the button's accent colour (Purple1)
    assert_eq!(tinted, ColourInfo::from_color4(osu_lazer::colour::from_hex("8c66ff")));
    // Escape hides it again
    h.key(osu_lazer::song_select::host::HostKey::Escape, true);
    h.key(osu_lazer::song_select::host::HostKey::Escape, false);
    run(&mut h, &mut t, 400.0);
    assert!(!h.options_open());
    assert_eq!(background(&h), before);
}

#[test]
fn settings_hint_caption_shows_its_hint_as_a_tooltip() {
    let Some(mut r) = rig() else { return };
    let root = r.tree.root();
    let with = osu_lazer::settings::form::form_field_caption_hint(&mut r.tree, root, "Hit animations", Some("When enabled, hit circles will play an animation."), None);
    let without = osu_lazer::settings::form::form_field_caption(&mut r.tree, root, "Cursor trail");
    assert_eq!(r.tree.valid_tooltip_content(with), Some(TooltipContent::Text("When enabled, hit circles will play an animation.".into())));
    assert!(r.tree.node(with).input.handle_positional_input);
    assert_eq!(r.tree.valid_tooltip_content(without), None);
}
