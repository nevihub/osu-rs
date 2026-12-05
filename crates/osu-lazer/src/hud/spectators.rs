//! `SpectatorList`: the "Spectators (n)" header and the list of users watching. Nobody watches an offline play, so the list stays empty
//! and hidden.
//!
//! lazer: osu.Game/Screens/Play/HUD/SpectatorList.cs

use super::util::*;
use osu_ui::*;

pub struct SpectatorList {
    pub root: NodeId,
    pub header: NodeId,
    pub main_flow: NodeId,
}

impl SpectatorList {
    pub fn add(tree: &mut Tree, parent: NodeId) -> SpectatorList {
        let root = composite(tree, parent, "SpectatorList");
        tree.set_auto_size_axes(root, Axes::Y);
        // `Empty().With(t => t.Size = new Vector2(100, 50))`
        let empty = composite(tree, root, "EmptyDrawable");
        tree.set_size(empty, v2(100.0, 50.0));
        let main_flow = tree.add(root, Kind::FillFlow);
        tree.set_direction(main_flow, FillDirection::Vertical);
        tree.set_auto_size_axes(main_flow, Axes::BOTH);
        let header = osu_text(tree, main_flow, "", OsuFont::get_font(Typeface::Torus, 12.0, FontWeight::Bold, false, false));
        tree.set_colour(header, col(super::counter_text::blue0()));
        let spectators_flow = tree.add(main_flow, Kind::FillFlow);
        tree.set_direction(spectators_flow, FillDirection::Vertical);
        tree.set_auto_size_axes(spectators_flow, Axes::BOTH);
        let pool = composite(tree, root, "DrawablePool");
        let _ = pool;
        // LoadComplete: `header.Text = SpectatorListStrings.SpectatorCount(0).ToUpper()`, `updateVisibility` (no spectators: the flow is
        // hidden), `updateAppearance` (`Width = header.DrawWidth`), `FadeInFromZero(200, OutQuint)`
        tree.set_text(header, "SPECTATORS (0)");
        tree.set_alpha(main_flow, 0.0);
        tree.flush_text();
        let w = tree.node(header).size.x;
        tree.set_width(root, w);
        tree.apply_op(root, Op::FadeInFromZero { duration: 200.0, easing: Easing::OutQuint });
        SpectatorList { root, header, main_flow }
    }

    /// `HeaderFont.Value = typeface` and `HeaderColour.Value = colour` (the Triangles skin's layout): `updateAppearance`.
    // lazer: SpectatorList.updateAppearance
    pub fn set_header_style(&self, tree: &mut Tree, typeface: Typeface, colour: Color4) {
        tree.set_font(self.header, OsuFont::get_font(typeface, 12.0, FontWeight::Bold, false, false));
        tree.set_colour(self.header, col(colour));
        tree.flush_text();
        let w = tree.node(self.header).size.x;
        tree.set_width(self.root, w);
    }
}
