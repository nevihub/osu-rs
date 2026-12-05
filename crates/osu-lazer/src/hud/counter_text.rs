//! `ArgonCounterTextComponent`: the segmented digits of the Argon HUD counters (a label, a wireframe layer and the text).
//!
//! lazer: osu.Game/Screens/Play/HUD/ArgonCounterTextComponent.cs ArgonCounterTextComponent (+ ArgonCounterSpriteText)

use super::util::*;
use osu_ui::*;

/// Both glyph stores of the counter text (`Tree::add_font_store` numbers).
#[derive(Clone, Copy, Debug)]
pub struct CounterStores {
    pub text: u8,
    pub wireframes: u8,
}

/// `OsuColour.Blue0`
pub fn blue0() -> Color4 {
    hex("99ddff")
}

pub struct CounterText {
    pub root: NodeId,
    pub label: NodeId,
    pub number_container: NodeId,
    pub wireframes: NodeId,
    pub text: NodeId,
    template_len: usize,
    show_label: bool,
}

impl CounterText {
    pub const LABEL_FONT_SIZE: f32 = 12.0;

    /// `new ArgonCounterTextComponent(anchor, label)` with `WireframeOpacity`, `ShowLabel` and the colours bound as `LoadComplete` does.
    pub fn add(tree: &mut Tree, parent: NodeId, anchor: Anchor, label: Option<&str>, stores: CounterStores, wireframe_opacity: f32, show_label: bool) -> CounterText {
        let root = composite(tree, parent, "ArgonCounterTextComponent");
        tree.set_anchor(root, anchor);
        tree.set_origin(root, anchor);
        tree.set_auto_size_axes(root, Axes::BOTH);

        let label_node = tree.add(root, Kind::Text);
        crate::text::init_osu_sprite_text(tree, label_node);
        tree.set_alpha(label_node, 0.0);
        tree.set_text(label_node, label.unwrap_or(""));
        tree.set_font(label_node, OsuFont::get_font(Typeface::Torus, Self::LABEL_FONT_SIZE, FontWeight::Bold, false, false));
        tree.set_margin(label_node, MarginPadding { left: 2.5, ..MarginPadding::ZERO });

        let number_container = composite(tree, root, "Container");
        tree.set_auto_size_axes(number_container, Axes::BOTH);
        tree.set_anchor(number_container, anchor);
        tree.set_origin(number_container, anchor);
        let wireframes = counter_sprite_text(tree, number_container, stores.wireframes);
        let text = counter_sprite_text(tree, number_container, stores.text);

        let mut me = CounterText { root, label: label_node, number_container, wireframes, text, template_len: 0, show_label: false };
        // LoadComplete: WireframeOpacity, ShowLabel, LabelColour, TextColour
        tree.set_alpha(wireframes, wireframe_opacity);
        me.set_show_label(tree, show_label);
        tree.set_colour(label_node, col(blue0()));
        tree.set_colour(text, col(Color4::WHITE));
        tree.set_colour(wireframes, col(Color4::WHITE));
        me
    }

    /// `ShowLabel.Value = v` (the bound handler): the label shows and the number moves 12 down.
    pub fn set_show_label(&mut self, tree: &mut Tree, show: bool) {
        self.show_label = show;
        tree.set_alpha(self.label, if show { 1.0 } else { 0.0 });
        tree.set_y(self.number_container, if show { 12.0 } else { 0.0 });
    }

    pub fn show_label(&self) -> bool {
        self.show_label
    }

    /// `Text = value`
    pub fn set_text(&self, tree: &mut Tree, value: &str) {
        tree.set_text(self.text, value);
    }

    /// `Text = value` from format arguments (no allocation once the buffers have grown).
    pub fn set_text_fmt(&self, tree: &mut Tree, args: std::fmt::Arguments<'_>) {
        tree.set_text_fmt(self.text, args);
    }

    /// `WireframeTemplate = new string('#', n)` (only when the length changes, as the callers check).
    pub fn set_wireframe_len(&mut self, tree: &mut Tree, n: usize) {
        if n == self.template_len {
            return;
        }
        self.template_len = n;
        tree.set_text_fmt(self.wireframes, format_args!("{:#<n$}", ""));
    }

    /// `WireframeTemplate = template` (the accuracy's `###`, `.##` and `#` parts).
    pub fn set_wireframe_template(&mut self, tree: &mut Tree, template: &str) {
        self.template_len = template.chars().count();
        tree.set_text(self.wireframes, template);
    }

    pub fn wireframe_len(&self) -> usize {
        self.template_len
    }
}

/// `ArgonCounterSpriteText`: an `OsuSpriteText` without shadow and full glyph height, on the texture glyph store, in the top right of its parent.
fn counter_sprite_text(tree: &mut Tree, parent: NodeId, store: u8) -> NodeId {
    let t = tree.add(parent, Kind::Text);
    crate::text::init_osu_sprite_text(tree, t);
    tree.set_type_name(t, "ArgonCounterSpriteText");
    tree.set_anchor(t, Anchor::TOP_RIGHT);
    tree.set_origin(t, Anchor::TOP_RIGHT);
    tree.set_shadow(t, false);
    tree.set_use_full_glyph_height(t, false);
    let fallback = tree.node(t).text.as_deref().map(|s| s.fallback_character).unwrap_or('?');
    tree.set_text_characters(t, None, fallback, '5');
    tree.set_spacing(t, v2(-2.0, 0.0));
    tree.set_font(t, FontUsage::new(Some(super::fonts::FONT_NAME), 1.0, None, false, false));
    tree.set_text_store(t, store);
    t
}
