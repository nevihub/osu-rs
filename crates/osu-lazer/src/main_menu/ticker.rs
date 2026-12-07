//! `SongTicker`: the now-playing title and artist that slide in at the top right when the beatmap changes.
//!
//! lazer: osu.Game/Screens/Menu/SongTicker.cs SongTicker

use crate::colour::opacity;
use crate::text::add_osu_sprite_text;
use osu_ui::*;

const FADE_DURATION: f64 = 800.0;

/// A handle to the ticker's nodes.
#[derive(Clone)]
pub struct SongTicker {
    root: NodeId,
    title: NodeId,
    artist: NodeId,
    circular: NodeId,
}

impl SongTicker {
    /// `new SongTicker { Anchor = TopRight, Origin = TopRight, Margin = (Right 15, Top 5) }` added to `parent`.
    /// lazer: SongTicker constructor; `show` runs once at once (`LoadComplete`: `beatmap.BindValueChanged(_ => Scheduler.AddOnce(show), true)`).
    pub fn new(tree: &mut Tree, parent: NodeId, title: &str, artist: &str) -> SongTicker {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "SongTicker");
        tree.set_anchor(root, Anchor::TOP_RIGHT);
        tree.set_origin(root, Anchor::TOP_RIGHT);
        tree.set_margin(root, MarginPadding { top: 5.0, left: 0.0, bottom: 0.0, right: 15.0 });
        tree.set_auto_size_axes(root, Axes::BOTH);

        // the shadow's holder: position (5, -5), padding -5, relative size
        let holder = tree.add(root, Kind::Container);
        tree.set_anchor(holder, Anchor::TOP_RIGHT);
        tree.set_origin(holder, Anchor::TOP_RIGHT);
        tree.set_position(holder, v2(5.0, -5.0));
        tree.set_padding(holder, MarginPadding::all(-5.0));
        tree.set_relative_size_axes(holder, Axes::BOTH);
        tree.set_size(holder, v2(1.0, 1.0));
        let circular = tree.add(holder, Kind::Container);
        tree.set_type_name(circular, "CircularContainer");
        tree.set_relative_size_axes(circular, Axes::BOTH);
        tree.set_size(circular, v2(1.0, 1.0));
        tree.set_masking(circular, true);
        tree.set_edge_effect(
            circular,
            EdgeEffect { kind: EdgeEffectType::Shadow, radius: 75.0, roundness: 0.0, offset: Vec2::ZERO, colour: opacity(Color4::new(0.04, 0.04, 0.04, 1.0), 0.3), hollow: false },
        );
        let bx = tree.add(circular, Kind::Box);
        tree.set_relative_size_axes(bx, Axes::BOTH);
        tree.set_size(bx, v2(1.0, 1.0));
        tree.set_always_present(bx, true);
        tree.set_alpha(bx, 0.0);

        let flow = tree.add(root, Kind::FillFlow);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_spacing(flow, v2(0.0, 3.0));
        let t = add_osu_sprite_text(tree, flow);
        tree.set_anchor(t, Anchor::TOP_RIGHT);
        tree.set_origin(t, Anchor::TOP_RIGHT);
        tree.set_font(t, OsuFont::get_font(Typeface::Torus, 24.0, FontWeight::Light, true, false));
        let a = add_osu_sprite_text(tree, flow);
        tree.set_anchor(a, Anchor::TOP_RIGHT);
        tree.set_origin(a, Anchor::TOP_RIGHT);
        tree.set_font(a, OsuFont::get_font(Typeface::Torus, 16.0, FontWeight::Regular, false, false));

        // `Alpha` starts at 1 in lazer (the show's `FadeInFromZero` takes it to 0 at once)
        let ticker = SongTicker { root, title: t, artist: a, circular };
        ticker.show(tree, title, artist);
        ticker
    }

    pub fn node(&self) -> NodeId {
        self.root
    }

    /// The `CircularContainer` whose corner radius follows its size (`CircularContainer.Update`).
    pub fn circular(&self) -> NodeId {
        self.circular
    }

    /// lazer: SongTicker.show: the text changes and the whole ticker fades in, stays 4 s and fades out.
    pub fn show(&self, tree: &mut Tree, title: &str, artist: &str) {
        tree.set_text(self.title, title);
        tree.set_text(self.artist, artist);
        let s = tree.apply_op(self.root, Op::FadeInFromZero { duration: FADE_DURATION / 2.0, easing: Easing::None });
        let s = tree.seq_delay(s, 4000.0);
        let s = tree.seq_then(s, 0.0);
        tree.seq_append_op(s, Op::FadeOut { duration: FADE_DURATION, easing: Easing::None });
    }

    /// `songTicker.Hide()` (`Drawable.Hide`: `FadeOut()`).
    pub fn hide(&self, tree: &mut Tree) {
        tree.apply_op(self.root, Op::FadeOut { duration: 0.0, easing: Easing::None });
    }
}
