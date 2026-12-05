//! `PlayerLoaderDisclaimer`: the notices at the left of the loader (epilepsy warning, loved and qualified maps).
//!
//! lazer: osu.Game/Screens/Play/PlayerLoaderDisclaimer.cs PlayerLoaderDisclaimer
//! lazer: osu.Game/Localisation/PlayerLoaderStrings.cs (the texts)

use super::events::{BeatmapStatus, LoaderBeatmap};
use super::widgets::Env;
use crate::song_select::ui::*;
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// One disclaimer in the tree.
pub struct Disclaimer {
    pub root: NodeId,
    background: NodeId,
    hovered: Rc<Cell<bool>>,
    shown_hover: Cell<bool>,
}

/// The disclaimers a beatmap gets, in the order `PlayerLoader.load` adds them: epilepsy warning, then loved or qualified. The
/// score processing notice needs the online API and is not part of this client.
pub fn disclaimer_texts(beatmap: &LoaderBeatmap) -> Vec<(&'static str, &'static str)> {
    let mut v = Vec::new();
    if beatmap.epilepsy_warning {
        v.push(("This beatmap contains scenes with rapidly flashing colours", "Please take caution if you are affected by epilepsy."));
    }
    match beatmap.status {
        BeatmapStatus::Loved => v.push(("This beatmap is loved", "No performance points will be awarded.\nLeaderboards may be reset.")),
        BeatmapStatus::Qualified => v.push(("This beatmap is qualified", "No performance points will be awarded.\nLeaderboards will be reset when the beatmap is ranked.")),
        BeatmapStatus::Other => {}
    }
    v
}

impl Disclaimer {
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &Env, parent: NodeId, title: &str, content: &str) -> Disclaimer {
        let root = named(tree, parent, "PlayerLoaderDisclaimer");
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_width(root, 1.0);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_masking(root, true);
        tree.set_corner_radius(root, 5.0);
        let background = fill_box(tree, root);
        tree.set_colour(background, ColourInfo::from_color4(env.provider.background4()));
        tree.set_alpha(background, 0.1);
        let pad = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(pad, Axes::X);
        tree.set_width(pad, 1.0);
        tree.set_auto_size_axes(pad, Axes::Y);
        tree.set_padding(pad, MarginPadding { left: 10.0, right: 10.0, top: 10.0, bottom: 10.0 });
        let bar = circle(tree, pad, &env.circulars);
        tree.set_width(bar, 7.0);
        tree.set_height(bar, 15.0);
        tree.set_margin(bar, MarginPadding { top: 2.0, ..MarginPadding::default() });
        tree.set_colour(bar, ColourInfo::from_color4(hex_colour("ffd966")));
        let flow = tree.add(pad, Kind::FillFlow);
        tree.set_relative_size_axes(flow, Axes::X);
        tree.set_width(flow, 1.0);
        tree.set_auto_size_axes(flow, Axes::Y);
        tree.set_padding(flow, MarginPadding { left: 12.0, ..MarginPadding::default() });
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_spacing(flow, v2(0.0, 2.0));
        for (s, f) in [(title, font(Typeface::Torus, 17.0, FontWeight::Bold)), (content, font(Typeface::Torus, 16.0, FontWeight::Medium))] {
            let tf = tree.add_text_flow(flow, "TextFlowContainer");
            tree.set_text_flow_auto_size_axes(tf, Axes::Y);
            tree.set_relative_size_axes(tf.outer, Axes::X);
            tree.set_width(tf.outer, 1.0);
            tree.text_flow_add_text(tf, "SpriteText", s, &mut |tree, t| tree.set_font(t, f.clone()));
        }
        tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        let hovered = Rc::new(Cell::new(false));
        let h = hovered.clone();
        input.set_handler(
            root,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                // handle hover so that users can hover the disclaimer to delay load if they want to read it
                EventKind::Hover => {
                    h.set(true);
                    true
                }
                EventKind::HoverLost => {
                    h.set(false);
                    false
                }
                EventKind::Click { .. } => true,
                _ => false,
            }),
        );
        Disclaimer { root, background, hovered, shown_hover: Cell::new(false) }
    }

    /// `updateFadeState`, on a change of the hover.
    pub fn update(&self, tree: &mut Tree) {
        let h = self.hovered.get();
        if self.shown_hover.get() != h {
            self.shown_hover.set(h);
            tree.apply_op(self.background, Op::FadeTo { alpha: if h { 1.0 } else { 0.1 }, duration: 500.0, easing: Easing::OutQuint });
        }
    }
}
