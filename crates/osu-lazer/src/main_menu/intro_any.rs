//! The intro the game starts with (`Loader.getIntroSequence`): `IntroCircles`, `IntroWelcome` or `IntroTriangles`, one handle for the host.
//!
//! lazer: osu.Game/Screens/Loader.cs `Loader.getIntroSequence` (the `Random` setting picks one of the three with `RNG.Next(0, 3)`),
//! osu.Game/Screens/Menu/IntroScreen.cs, IntroCircles.cs, IntroWelcome.cs, IntroTriangles.cs
//!
//! The host (`osu-app::lazer_menu`) runs the same frame for each: [`Intro::set_time`] with the milliseconds since the intro started, the tree's
//! update, [`Intro::after_update`]; an [`IntroEvent::Finished`] is the moment the screen pushes the main menu (`LoadMenu`).

use super::events::Assets;
use super::intro::{IntroEvent, IntroTriangles};
use super::intro_circles::MENU_DELAY as CIRCLES_MENU_DELAY;
use super::intro_welcome::IntroWelcome;
use super::beat::BeatSource;
use super::logo::OsuLogo;
use crate::report::Reporter;
use crate::rng;
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// lazer: `OsuConfigManager` `IntroSequence`, `Configuration/IntroSequence.cs`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IntroKind {
    Circles,
    Welcome,
    Triangles,
}

impl IntroKind {
    /// The setting's index (Circles 0, Welcome 1, Triangles 2, Random 3). `Random` draws `RNG.Next(0, 3)` from the framework generator
    /// (`osu_lazer::rng`).
    pub fn from_setting(index: u8) -> IntroKind {
        let i = if index >= 3 { rng::next_int(3) } else { i32::from(index) };
        match i {
            0 => IntroKind::Circles,
            1 => IntroKind::Welcome,
            _ => IntroKind::Triangles,
        }
    }

    /// `IntroScreen.BeatmapHash`: the hash of the themed beatmap set (the track) of the intro.
    pub fn beatmap_hash(self) -> &'static str {
        match self {
            IntroKind::Circles => "3c8b1fcc9434dbb29e2fb613d3b9eada9d7bb6c125ceb32396c3b53437280c83",
            IntroKind::Welcome => "64e00d7022195959bfa3109d09c2e2276c8f12f486b91fcf6175583e973b48f2",
            IntroKind::Triangles => "a1556d0801b3a6b175dda32ef546f0ec812b400499f575c44fccbe9c67f9b1e5",
        }
    }

    /// `IntroScreen.BeatmapFile`: the `.osz` of the themed beatmap in the game's resources (`Tracks/<file>`).
    pub fn beatmap_file(self) -> &'static str {
        match self {
            IntroKind::Circles => "circles.osz",
            IntroKind::Welcome => "welcome.osz",
            IntroKind::Triangles => "triangles.osz",
        }
    }

    /// `IntroScreen.SeeyaSampleName`: the goodbye voice (`Intro/Welcome/seeya` for `IntroWelcome`).
    pub fn seeya_sample(self) -> &'static str {
        match self {
            IntroKind::Welcome => "Intro/Welcome/seeya",
            _ => "Intro/seeya",
        }
    }
}

/// One of the three intros, built into the tree.
#[derive(Clone)]
pub enum Intro {
    /// `IntroCircles`: the logo plays its own intro (`OsuLogo.PlayIntro`); the clock is the milliseconds since the start.
    Circles { logo: OsuLogo, time: Rc<Cell<f64>> },
    Welcome(IntroWelcome),
    Triangles(IntroTriangles),
}

impl Intro {
    /// The intro's drawables in `game` (the container the screens live in). `logo` is the menu's logo (`IntroCircles` animates it).
    pub fn build(kind: IntroKind, tree: &mut Tree, game: NodeId, logo: Option<&OsuLogo>, assets: &mut Assets, ruleset_icons: &[&str]) -> Intro {
        match kind {
            IntroKind::Circles => Intro::Circles { logo: logo.expect("IntroCircles animates the menu's logo").clone(), time: Rc::default() },
            IntroKind::Welcome => Intro::Welcome(IntroWelcome::build(tree, game, assets)),
            IntroKind::Triangles => Intro::Triangles(IntroTriangles::build(tree, game, assets, ruleset_icons)),
        }
    }

    pub fn kind(&self) -> IntroKind {
        match self {
            Intro::Circles { .. } => IntroKind::Circles,
            Intro::Welcome(_) => IntroKind::Welcome,
            Intro::Triangles(_) => IntroKind::Triangles,
        }
    }

    /// The pictures this intro draws only late (the Triangles logo at `LOGO_1`): the host uploads them at attach, before the first frame.
    pub fn prewarm_images(&self, tree: &Tree) -> Vec<osu_render::UiImage> {
        match self {
            Intro::Triangles(t) => t.prewarm_images(tree),
            Intro::Circles { .. } | Intro::Welcome(_) => Vec::new(),
        }
    }

    /// The sequence's own node, when it has one apart from the logo.
    pub fn node(&self) -> Option<NodeId> {
        match self {
            Intro::Circles { .. } => None,
            Intro::Welcome(w) => Some(w.node()),
            Intro::Triangles(t) => Some(t.node()),
        }
    }

    /// The first frame: the sequence's timeline from its time 0.
    ///
    /// lazer: `IntroCircles.LogoArriving` (`logo.MoveTo(0.5); logo.ScaleTo(1); logo.FadeIn(); logo.PlayIntro()`), `WelcomeIntroSequence.LoadComplete`,
    /// `TrianglesIntroSequence.LoadComplete`
    pub fn start(&self, tree: &mut Tree) {
        match self {
            Intro::Circles { logo, .. } => {
                let n = logo.node();
                // `IntroScreen.LogoArriving`: `logo.MoveTo(new Vector2(0.5f))`, then `IntroCircles.LogoArriving`
                tree.apply_op(n, Op::MoveTo { position: v2(0.5, 0.5), duration: 0.0, easing: Easing::None });
                tree.apply_op(n, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 0.0, easing: Easing::None });
                tree.apply_op(n, Op::FadeIn { duration: 0.0, easing: Easing::None });
                logo.play_intro(tree);
            }
            Intro::Welcome(w) => w.start(tree),
            Intro::Triangles(t) => t.start(tree),
        }
    }

    /// The sequence's clock: milliseconds since [`Intro::start`].
    pub fn set_time(&self, tree: &mut Tree, ms: f64) {
        match self {
            Intro::Circles { time, .. } => time.set(ms),
            Intro::Welcome(w) => w.set_time(tree, ms),
            Intro::Triangles(t) => t.set_time(tree, ms),
        }
    }

    /// Before the frame's `Tree::update`: the logo of `IntroCircles` runs its own update (`OsuLogo.Update`, the beat model), as the main menu's screen does
    /// for it once it is entered.
    pub fn before_update(&self, tree: &mut Tree, src: &BeatSource, rep: &mut dyn Reporter, time: f64) {
        match self {
            Intro::Circles { logo, .. } => logo.update(tree, src, rep, time, 1.0),
            Intro::Welcome(_) | Intro::Triangles(_) => {}
        }
    }

    /// After the frame's first `Tree::update`: the welcome visualiser's own `Update` (it runs after its parents' transforms, so the container's
    /// fade-in from alpha 0 has made it present in the frame it starts).
    pub fn update_visualiser(&self, tree: &Tree, src: &BeatSource, time: f64) {
        if let Intro::Welcome(w) = self {
            w.update_visualiser(tree, src, time);
        }
    }

    /// The piano sample's frequency bins now, for the welcome intro's visualiser (other intros have no such source).
    pub fn set_sample_bins(&self, bins: &[f32]) {
        if let Intro::Welcome(w) = self {
            w.set_sample_bins(bins);
        }
    }

    /// After the frame's `Tree::update`. `true`: the tree changed and needs another `Tree::update`.
    pub fn after_update(&self, tree: &mut Tree, events: &mut Vec<IntroEvent>) -> bool {
        match self {
            Intro::Circles { time, .. } => {
                // `Scheduler.AddDelayed(LoadMenu, delay_for_menu - TRACK_START_DELAY)` inside the 600 ms one: the menu loads at `delay_for_menu`
                if time.get() >= CIRCLES_MENU_DELAY {
                    events.push(IntroEvent::Finished);
                }
                false
            }
            Intro::Welcome(w) => w.after_update(tree, events),
            Intro::Triangles(t) => t.after_update(tree, events),
        }
    }

    /// The intro's drawables leave the tree (the screen was suspended by the menu). `IntroCircles` has none of its own.
    pub fn remove(&self, tree: &mut Tree) {
        if let Some(n) = self.node() {
            tree.remove(n);
        }
    }

    /// lazer: `IntroTriangles` ends with `GameWideFlash` over the game (the host adds it); the others have none.
    pub fn has_flash(&self) -> bool {
        matches!(self, Intro::Triangles(_))
    }
}
