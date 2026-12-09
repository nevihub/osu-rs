//! lazer's default intro (`IntroSequence.Triangles`, `OsuConfigManager`): the "welcome to osu!" text, the glitching triangles, the ruleset
//! icons flying by and the lazer logo drawing itself, then a white flash into the main menu.
//!
//! lazer: osu.Game/Screens/Menu/IntroTriangles.cs `IntroTriangles.TrianglesIntroSequence` (the drawables and their timeline; the screen
//! around it is `IntroScreen`: the app plays the welcome sample, starts the track and pushes the menu, see `osu-app`)
//!
//! The sequence runs on its own clock (lazer: `new InterpolatingFramedClock(new DecouplingFramedClock(...))` started when the sequence is
//! added): the host calls [`IntroTriangles::set_time`] with the milliseconds since then before each `Tree::update`, and
//! [`IntroTriangles::after_update`] after it (`GlitchingTriangles.Update` runs after the frame's transforms).
//!
//! The ruleset icons are one per available ruleset (`RulesetFlow.load`); this client has osu! only, so the app passes `["RulesetOsu"]`,
//! the oracle's own case (tree golden `intro-triangles`, `tests/it/intro_slice.rs`).
//!
//! shortcut: the outline triangles are drawn
//! by `Triangle` (`DrawTriangle`: a quad whose top corners are the apex, no edge smoothing). Not ported: `GameWideFlash` is added by the host (`MainMenuScreen` hosts it above
//! the screens, see `osu-app::lazer_menu`).

use super::events::Assets;
use crate::results::widgets::constrain_icon;
use crate::rng;
use crate::text::init_osu_sprite_text;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const TEXT_1: f64 = 200.0;
const TEXT_2: f64 = 400.0;
const TEXT_3: f64 = 700.0;
const TEXT_4: f64 = 900.0;
const TEXT_GLITCH: f64 = 1060.0;

const RULESETS_1: f64 = 1450.0;
const RULESETS_2: f64 = 1650.0;
const RULESETS_3: f64 = 1850.0;

const LOGO_SCALE_DURATION: f64 = 920.0;
const LOGO_1: f64 = 2080.0;
const LOGO_2: f64 = LOGO_1 + LOGO_SCALE_DURATION;

/// `GlitchingTriangles.time_between_triangles`
const TIME_BETWEEN_TRIANGLES: f64 = 22.0;

/// When the sequence ends (`LoadMenu` is called, the flash starts): milliseconds on the sequence's clock.
pub const END_MS: f64 = LOGO_2;

/// `IntroCircles.TRACK_START_DELAY`: `IntroTriangles` starts the track this long after the sequence was added (no themed intro).
pub const TRACK_START_DELAY: f64 = 600.0;

/// `GameWideFlash.flash_length`
pub const FLASH_LENGTH: f64 = 1000.0;

struct Inner {
    root: NodeId,
    clock: ClockId,
    triangles: NodeId,
    welcome_text: NodeId,
    rulesets: NodeId,
    constrained: Vec<NodeId>,
    logo_secondary: NodeId,
    lazer_logo: NodeId,
    highlight: NodeId,
    background: NodeId,
    /// `GlitchingTriangles.lastGenTime`
    last_gen: Cell<Option<f64>>,
    /// the `lazerLogo.FadeOut().OnComplete` ran (set inside the tree update, taken by `after_update`)
    finished: Rc<Cell<bool>>,
    handled: Cell<bool>,
    /// the pieces `Update` reads, per frame
    time: Cell<f64>,
    triangles_made: RefCell<Vec<NodeId>>,
}

/// `TrianglesIntroSequence` in the tree. Cloning gives another handle to the same sequence.
#[derive(Clone)]
pub struct IntroTriangles(Rc<Inner>);

/// What a frame of the sequence tells the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntroEvent {
    /// `lazerLogo.FadeOut().OnComplete`: the logo of the menu appears, the picture shows, the flash starts and the menu loads.
    Finished,
}

fn rel(tree: &mut Tree, n: NodeId) {
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_size(n, v2(1.0, 1.0));
}

fn centre(tree: &mut Tree, n: NodeId) {
    tree.set_anchor(n, Anchor::CENTRE);
    tree.set_origin(n, Anchor::CENTRE);
}

impl IntroTriangles {
    /// `new TrianglesIntroSequence(logo, ...) { RelativeSizeAxes = Both }` added to `parent` and loaded. `ruleset_icons` are the
    /// `OsuIcon` names of `RulesetFlow`'s icons (`RulesetStore.AvailableRulesets`: `RulesetOsu`, `RulesetTaiko`, `RulesetCatch`, `RulesetMania`).
    pub fn build(tree: &mut Tree, parent: NodeId, assets: &mut Assets, ruleset_icons: &[&str]) -> IntroTriangles {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "TrianglesIntroSequence");
        rel(tree, root);
        let clock = tree.add_clock(0.0);
        tree.set_clock(root, Some(clock));

        // GlitchingTriangles { Alpha = 0, Anchor/Origin = Centre, Size = (0.4, 0.16) }
        let triangles = tree.add(root, Kind::Container);
        tree.set_type_name(triangles, "GlitchingTriangles");
        rel(tree, triangles);
        tree.set_size(triangles, v2(0.4, 0.16));
        centre(tree, triangles);
        tree.set_alpha(triangles, 0.0);

        // welcomeText: OsuSpriteText { Anchor/Origin = Centre, Padding bottom 10, Font = Light 42, Alpha = 1, Spacing = (5) }
        let welcome_text = tree.add(root, Kind::Text);
        init_osu_sprite_text(tree, welcome_text);
        centre(tree, welcome_text);
        tree.set_padding(welcome_text, MarginPadding { bottom: 10.0, ..MarginPadding::ZERO });
        tree.set_font(welcome_text, OsuFont::get_font(Typeface::Torus, 42.0, FontWeight::Light, false, false));
        tree.set_alpha(welcome_text, 1.0);
        tree.set_spacing(welcome_text, v2(5.0, 5.0));

        // rulesetsScale { RelativeSizeAxes = Both, Anchor/Origin = Centre, Children = { rulesets = new RulesetFlow() } }
        let rulesets_scale = tree.add(root, Kind::Container);
        rel(tree, rulesets_scale);
        centre(tree, rulesets_scale);
        let rulesets = tree.add(rulesets_scale, Kind::FillFlow);
        tree.set_type_name(rulesets, "RulesetFlow");
        tree.set_auto_size_axes(rulesets, Axes::BOTH);
        centre(tree, rulesets);
        let mut constrained = Vec::new();
        for name in ruleset_icons {
            // `ConstrainedIconContainer { Icon = ruleset.CreateIcon(), Size = (30) }`
            let c = tree.add(rulesets, Kind::Container);
            tree.set_type_name(c, "ConstrainedIconContainer");
            tree.set_size(c, v2(30.0, 30.0));
            let glyph = assets.osu_icon(name);
            let icon = osu_ui::icons::add_sprite_icon(tree, c, glyph);
            let _ = icon;
            constrained.push(c);
        }

        // logoContainerSecondary { RelativeSizeAxes = Both, Anchor/Origin = Centre, Child = lazerLogo }
        let logo_secondary = tree.add(root, Kind::Container);
        rel(tree, logo_secondary);
        centre(tree, logo_secondary);
        let lazer_logo = tree.add(logo_secondary, Kind::Container);
        tree.set_type_name(lazer_logo, "LazerLogo");
        centre(tree, lazer_logo);
        tree.set_size(lazer_logo, v2(960.0, 960.0));
        let highlight = logo_animation(tree, lazer_logo, assets.large_texture("Intro/Triangles/logo-highlight"), Color4::WHITE);
        let background = logo_animation(tree, lazer_logo, assets.large_texture("Intro/Triangles/logo-background"), Color4::new(0.6, 0.6, 0.6, 1.0));

        IntroTriangles(Rc::new(Inner {
            root,
            clock,
            triangles,
            welcome_text,
            rulesets,
            constrained,
            logo_secondary,
            lazer_logo,
            highlight,
            background,
            last_gen: Cell::new(None),
            finished: Rc::new(Cell::new(false)),
            handled: Cell::new(false),
            time: Cell::new(0.0),
            triangles_made: RefCell::new(Vec::new()),
        }))
    }

    pub fn node(&self) -> NodeId {
        self.0.root
    }

    /// The intro logo's pictures (the highlight and background standalones): the host uploads them at attach, so the frame the logo
    /// first draws at [`LOGO_1`] does not pay their upload inside its render submit.
    pub fn prewarm_images(&self, tree: &Tree) -> Vec<osu_render::UiImage> {
        [self.0.highlight, self.0.background]
            .into_iter()
            .filter_map(|n| tree.node(n).sprite.as_ref().and_then(|s| s.texture.as_ref()).map(|t| t.image()))
            .collect()
    }

    /// The sequence's clock (`InterpolatingFramedClock`): milliseconds since the sequence started.
    pub fn set_time(&self, tree: &mut Tree, ms: f64) {
        self.0.time.set(ms);
        tree.set_clock_time(self.0.clock, ms);
        // `LazerLogo.Progress` is `TransformTo(nameof(Progress), 1f, logo_scale_duration)` from `logo_1`: linear, the start value 0
        let p = ((ms - LOGO_1) / LOGO_SCALE_DURATION).clamp(0.0, 1.0) as f32;
        if !self.0.handled.get() {
            for n in [self.0.highlight, self.0.background] {
                tree.set_logo_progress(n, Some(p));
            }
        }
    }

    /// lazer: `TrianglesIntroSequence.LoadComplete`: the whole timeline, from the sequence's time 0.
    pub fn start(&self, tree: &mut Tree) {
        let i = &*self.0;
        const SCALE_START: f32 = 1.2;
        const SCALE_ADJUST: f32 = 0.8;
        // rulesets.Hide(); lazerLogo.Hide()
        tree.apply_op(i.rulesets, Op::FadeOut { duration: 0.0, easing: Easing::None });
        tree.apply_op(i.lazer_logo, Op::FadeOut { duration: 0.0, easing: Easing::None });

        let seq = tree.begin_absolute_sequence(i.root, 0.0, true);
        let at = |tree: &mut Tree, delay: f64, f: &mut dyn FnMut(&mut Tree)| {
            tree.begin_delayed_sequence(i.root, delay, true);
            f(tree);
            tree.end_delayed_sequence(i.root, delay, true);
        };
        let text = i.welcome_text;
        let set_text = |tree: &mut Tree, s: &'static str| {
            let q = tree.apply_op(text, Op::FadeIn { duration: 0.0, easing: Easing::None });
            tree.seq_on_complete(q, move |tree, n| tree.set_text(n, s));
        };
        at(tree, TEXT_1, &mut |tree| set_text(tree, "wel"));
        at(tree, TEXT_2, &mut |tree| set_text(tree, "welcome"));
        at(tree, TEXT_3, &mut |tree| set_text(tree, "welcome to"));
        at(tree, TEXT_4, &mut |tree| {
            set_text(tree, "welcome to osu!");
            tree.apply_op(text, Op::SpacingTo { spacing: v2(50.0, 0.0), duration: 5000.0, easing: Easing::None });
        });
        at(tree, TEXT_GLITCH, &mut |tree| {
            tree.apply_op(i.triangles, Op::FadeIn { duration: 0.0, easing: Easing::None });
        });
        let rulesets_scale = tree.node(i.rulesets).parent.expect("the ruleset flow has a parent");
        at(tree, RULESETS_1, &mut |tree| {
            tree.apply_op(rulesets_scale, Op::ScaleTo { scale: v2(0.8, 0.8), duration: 1000.0, easing: Easing::None });
            let s = tree.apply_op(i.rulesets, Op::FadeIn { duration: 0.0, easing: Easing::None });
            let s = tree.seq_append_op(s, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::SpacingTo { spacing: v2(200.0, 0.0), duration: 0.0, easing: Easing::None });
            let s = tree.apply_op(text, Op::FadeOut { duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::Expire { calculate_lifetime_start: false });
            let s = tree.apply_op(i.triangles, Op::FadeOut { duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::Expire { calculate_lifetime_start: false });
        });
        at(tree, RULESETS_2, &mut |tree| {
            let s = tree.apply_op(i.rulesets, Op::ScaleTo { scale: v2(2.0, 2.0), duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::SpacingTo { spacing: v2(30.0, 0.0), duration: 0.0, easing: Easing::None });
        });
        at(tree, RULESETS_3, &mut |tree| {
            let s = tree.apply_op(i.rulesets, Op::ScaleTo { scale: v2(4.0, 4.0), duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::SpacingTo { spacing: v2(10.0, 0.0), duration: 0.0, easing: Easing::None });
            tree.apply_op(rulesets_scale, Op::ScaleTo { scale: v2(1.3, 1.3), duration: 1000.0, easing: Easing::None });
        });
        at(tree, LOGO_1, &mut |tree| {
            tree.apply_op(i.rulesets, Op::FadeOut { duration: 0.0, easing: Easing::None });
            // matching flyte curve y = 0.25x^2 + (max(0, x - 0.7) / 0.3) ^ 5
            let s = tree.apply_op(i.lazer_logo, Op::FadeIn { duration: 0.0, easing: Easing::None });
            let s = tree.seq_append_op(s, Op::ScaleTo { scale: v2(SCALE_START, SCALE_START), duration: 0.0, easing: Easing::None });
            let s = tree.seq_then(s, 0.0);
            let s = tree.seq_delay(s, LOGO_SCALE_DURATION * f64::from(0.7f32));
            let target = SCALE_START - SCALE_ADJUST;
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(target, target), duration: LOGO_SCALE_DURATION * f64::from(0.3f32), easing: Easing::InQuint });
            // lazerLogo.TransformTo(nameof(LazerLogo.Progress), 1f, logo_scale_duration): `set_time` writes it
            let s = tree.apply_op(i.logo_secondary, Op::ScaleTo { scale: v2(SCALE_START, SCALE_START), duration: 0.0, easing: Easing::None });
            let s = tree.seq_then(s, 0.0);
            let end = SCALE_START - SCALE_ADJUST * 0.25;
            tree.seq_append_op(s, Op::ScaleTo { scale: v2(end, end), duration: LOGO_SCALE_DURATION, easing: Easing::InQuad });
        });
        let finished = i.finished.clone();
        at(tree, LOGO_2, &mut |tree| {
            let s = tree.apply_op(i.lazer_logo, Op::FadeOut { duration: 0.0, easing: Easing::None });
            let finished = finished.clone();
            tree.seq_on_complete(s, move |_, _| finished.set(true));
        });
        tree.end_absolute_sequence(seq);
    }

    /// After the frame's `Tree::update` (the transforms are applied): `GlitchingTriangles.Update` and the end of the sequence. Returns the
    /// events, and `true` when the tree changed and needs another `Tree::update` (a triangle was added, the logo removed).
    pub fn after_update(&self, tree: &mut Tree, events: &mut Vec<IntroEvent>) -> bool {
        let i = &*self.0;
        let mut changed = false;
        let now = i.time.get();
        // `if (!IsPresent) return` of `Drawable.UpdateSubTree`: Update runs only while the container is shown
        let alive = tree.node(i.root).alive.contains(&i.triangles);
        if alive && tree.node(i.triangles).is_present() {
            let due = match i.last_gen.get() {
                None => true,
                Some(last) => now - last > TIME_BETWEEN_TRIANGLES,
            };
            if due {
                i.last_gen.set(Some(i.last_gen.get().unwrap_or(now) + TIME_BETWEEN_TRIANGLES));
                // new OutlineTriangle(RNG.NextBool(), (RNG.NextSingle() + 0.2f) * 80) { RelativePositionAxes = Both, Position = (RNG.NextSingle(), RNG.NextSingle()) }
                let outline_only = rng::next_double() < 0.5;
                let size = (rng::next_single() + 0.2) * 80.0;
                let (x, y) = (rng::next_single(), rng::next_single());
                let t = outline_triangle(tree, i.triangles, outline_only, size);
                tree.set_relative_position_axes(t, Axes::BOTH);
                tree.set_position(t, v2(x, y));
                // triangle.FadeOutFromOne(120)
                tree.apply_op(t, Op::FadeOutFromOne { duration: 120.0, easing: Easing::None });
                i.triangles_made.borrow_mut().push(t);
                changed = true;
            }
        }
        // `ConstrainedIconContainer.Update`
        // (it is updated only while the ruleset flow above it is present)
        if tree.node(i.rulesets).is_present() {
            for &c in &i.constrained {
                // `InternalChild.Anchor = Origin = Centre`
                if let Some(&icon) = tree.node(c).children.first() {
                    centre(tree, icon);
                }
                constrain_icon(tree, c);
            }
        }
        if i.finished.get() && !i.handled.get() {
            i.handled.set(true);
            // logoContainerSecondary.Remove(lazerLogo, true)
            tree.remove(i.lazer_logo);
            events.push(IntroEvent::Finished);
            changed = true;
        }
        changed
    }

    /// The glitching triangles made so far (tests).
    pub fn triangle_count(&self) -> usize {
        self.0.triangles_made.borrow().len()
    }

    /// The sequence's `welcomeText` (tests).
    pub fn welcome_text(&self) -> NodeId {
        self.0.welcome_text
    }
}

/// `new LogoAnimation { RelativeSizeAxes = Both, Texture = ..., Colour = ... }`: a sprite through `sh_LogoAnimation`, always present.
fn logo_animation(tree: &mut Tree, parent: NodeId, texture: Option<Texture>, colour: Color4) -> NodeId {
    let n = tree.add(parent, Kind::Sprite);
    tree.set_type_name(n, "LogoAnimation");
    rel(tree, n);
    tree.set_texture(n, texture);
    tree.set_colour(n, ColourInfo::from_color4(colour));
    // `IsPresent => true`
    tree.set_always_present(n, true);
    tree.set_logo_progress(n, Some(0.0));
    n
}

/// `GlitchingTriangles.OutlineTriangle`: a `BufferedContainer(cachedFrameBuffer: true)` of `size` holding a white `Triangle`, and, when
/// `outline_only`, a black one of `size - 5` over it with no blending; the container blends additively.
fn outline_triangle(tree: &mut Tree, parent: NodeId, outline_only: bool, size: f32) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, "OutlineTriangle");
    tree.set_buffered(n, Some(Buffered { cached: true, ..Buffered::default() }));
    tree.set_size(n, v2(size, size));
    let t = triangle(tree, n);
    rel(tree, t);
    if outline_only {
        let inner = triangle(tree, n);
        centre(tree, inner);
        tree.set_colour(inner, ColourInfo::from_color4(Color4::BLACK));
        tree.set_size(inner, v2(size - 5.0, size - 5.0));
        tree.set_blending(inner, BlendingParameters::NONE);
    }
    tree.set_blending(n, BlendingParameters::ADDITIVE);
    n
}

/// lazer: `IntroTriangles.TrianglesIntroSequence.GameWideFlash` (added to the game): a white additive box over everything that fades out
/// from 1 over [`FLASH_LENGTH`] ms (`Easing.Out`).
pub fn game_wide_flash(tree: &mut Tree, parent: NodeId) -> NodeId {
    let n = tree.add(parent, Kind::Box);
    tree.set_type_name(n, "GameWideFlash");
    rel(tree, n);
    tree.set_colour(n, ColourInfo::from_color4(Color4::WHITE));
    tree.set_blending(n, BlendingParameters::ADDITIVE);
    tree.apply_op(n, Op::FadeOutFromOne { duration: FLASH_LENGTH, easing: Easing::Out });
    n
}

/// [`game_wide_flash`] for an osu-rs flash choice (`Settings::intro_flash`): 0 Full is lazer's flash exactly, 1 Dimmed starts at
/// [`DIMMED_FLASH_ALPHA`] and fades out over the same time with the same easing, 2 Off adds nothing. (osu-rs's own, eye comfort.)
pub fn game_wide_flash_for(tree: &mut Tree, parent: NodeId, choice: u8) -> Option<NodeId> {
    match choice {
        0 => Some(game_wide_flash(tree, parent)),
        1 => {
            let n = game_wide_flash(tree, parent);
            let s = tree.apply_op(n, Op::FadeTo { alpha: DIMMED_FLASH_ALPHA, duration: 0.0, easing: Easing::None });
            tree.seq_append_op(s, Op::FadeOut { duration: FLASH_LENGTH, easing: Easing::Out });
            Some(n)
        }
        _ => None,
    }
}

/// The first alpha of the dimmed flash (a quarter of lazer's).
pub const DIMMED_FLASH_ALPHA: f32 = 0.25;

/// The exit's logo (lazer: `IntroScreen.LogoArriving(logo, resuming: true)`, run on the logo when the main menu is left for good).
///
/// `OsuScreen.applyArrivingDefaults` appends it with `logo.AppendAnimatingAction(.., waitForPrevious: true)` (the logo's own scheduler, so it
/// runs in the logo's update, after the button system's: the `Exit` state's move to the centre was scheduled before it). Then:
/// `OsuScreen.LogoArriving` fades the logo out over 300 ms, and the intro's override moves it to the centre and scales it to 1 (over 350 ms
/// when it is shown, at once when it is not), shows it again, and over the next 4.5 s turns it to 20 degrees while it fades out over 3 s.
///
/// lazer: osu.Game/Screens/Menu/IntroScreen.cs IntroScreen.LogoArriving, osu.Game/Screens/OsuScreen.cs OsuScreen.LogoArriving
pub fn outro_logo(logo: &super::logo::OsuLogo, at: f64) {
    const QUICK_APPEAR: f64 = 350.0;
    const EXIT_DELAY: f64 = 3000.0;
    let handle = logo.clone();
    logo.schedule(at, move |tree, _rep| {
        let n = handle.node();
        // OsuScreen.LogoArriving: `logo.FadeOut(300, Easing.OutQuint)`
        tree.apply_op(n, Op::FadeOut { duration: 300.0, easing: Easing::OutQuint });
        // IntroScreen.LogoArriving: `logo.Colour = Color4.White`
        tree.set_colour(n, ColourInfo::from_color4(Color4::WHITE));
        let initial_movement_time = if tree.node(n).alpha > 0.2 { QUICK_APPEAR } else { 0.0 };
        tree.apply_op(n, Op::MoveTo { position: v2(0.5, 0.5), duration: initial_movement_time, easing: Easing::OutQuint });
        let s = tree.apply_op(n, Op::ScaleTo { scale: v2(1.0, 1.0), duration: initial_movement_time, easing: Easing::OutQuint });
        let s = tree.seq_append_op(s, Op::FadeIn { duration: QUICK_APPEAR, easing: Easing::OutQuint });
        let s = tree.seq_then(s, 0.0);
        let s = tree.seq_append_op(s, Op::RotateTo { rotation: 20.0, duration: EXIT_DELAY * 1.5, easing: Easing::None });
        tree.seq_append_op(s, Op::FadeOut { duration: EXIT_DELAY, easing: Easing::None });
    });
}

/// framework `Triangle`: `Size = Vector2.One`, the white pixel, drawn as a triangle.
fn triangle(tree: &mut Tree, parent: NodeId) -> NodeId {
    let t = tree.add(parent, Kind::Box);
    tree.set_type_name(t, "Triangle");
    tree.set_sprite_triangle(t, true);
    tree.set_size(t, v2(1.0, 1.0));
    t
}

#[cfg(test)]
mod flash_tests {
    use super::*;

    fn flash_alpha(choice: u8, at: f64) -> Option<f32> {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        tree.set_clock_time(ClockId(0), 0.0);
        let n = game_wide_flash_for(&mut tree, root, choice);
        tree.update();
        let has_node = tree.node(root).children.iter().any(|c| tree.node(*c).type_name == Some("GameWideFlash"));
        assert_eq!(has_node, n.is_some(), "choice {choice}: node present only when a flash was made");
        tree.set_clock_time(ClockId(0), at);
        tree.update();
        n.map(|n| tree.node(n).alpha)
    }

    /// The flash right after the intro ends: Full is lazer's 1.0, Dimmed a quarter of it, Off adds no node.
    #[test]
    fn flash_starts_at_full_dimmed_or_not_at_all() {
        assert!((flash_alpha(0, 0.0).unwrap() - 1.0).abs() < 1e-6);
        assert!((flash_alpha(1, 0.0).unwrap() - 0.25).abs() < 1e-6);
        assert_eq!(flash_alpha(2, 0.0), None);
    }

    /// The logo pictures the host uploads at attach, so the logo's first frame (`LOGO_1`) pays no upload: both standalones, two
    /// different pictures (skipped without the lazer assets, as the intro tree tests skip).
    #[test]
    fn intro_logo_pictures_are_named_for_attach_upload() {
        let assets_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
        if !assets_dir.join("Fonts.Torus.Torus-Light.bin").exists() || !assets_dir.join("Textures.Intro.Triangles.logo-highlight.png").exists() {
            return;
        }
        let mut tree = Tree::new();
        let root = tree.root();
        let mut assets = Assets::load(&assets_dir);
        let intro = IntroTriangles::build(&mut tree, root, &mut assets, &["RulesetOsu"]);
        let images = intro.prewarm_images(&tree);
        assert_eq!(images.len(), 2, "highlight and background");
        assert_ne!(images[0], images[1], "two different logo pictures");
    }

    /// Dimmed fades with the same easing and length: at every time it is a quarter of Full, and it is gone after FLASH_LENGTH.
    #[test]
    fn dimmed_flash_is_a_quarter_of_full_all_the_way() {
        for t in [100.0, 400.0, 700.0, 999.0] {
            let (f, d) = (flash_alpha(0, t).unwrap(), flash_alpha(1, t).unwrap());
            assert!((d - f * 0.25).abs() < 1e-4, "t={t}: full {f}, dimmed {d}");
        }
        assert!(flash_alpha(1, FLASH_LENGTH + 1.0).unwrap() < 1e-6);
    }
}
