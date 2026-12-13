//! `OsuSpriteText` and `OsuTextFlowContainer`.
//!
//! lazer: osu.Game/Graphics/Sprites/OsuSpriteText.cs OsuSpriteText
//! lazer: osu.Game/Graphics/Containers/OsuTextFlowContainer.cs OsuTextFlowContainer

use osu_ui::*;

/// lazer: osu.Framework/Localisation/RomanisableString.cs RomanisableString.GetPreferred.
/// The preference only matters if both spellings are available.
pub(crate) fn preferred_text<'a>(original: &'a str, romanised: &'a str, prefer_unicode: bool) -> &'a str {
    if romanised.is_empty() || (prefer_unicode && !original.is_empty()) { original } else { romanised }
}

/// `new OsuSpriteText()`: `Shadow = true`, `Font = OsuFont.Default`.
pub fn add_osu_sprite_text(tree: &mut Tree, parent: NodeId) -> NodeId {
    let t = tree.add(parent, Kind::Text);
    init_osu_sprite_text(tree, t);
    t
}

/// The constructor of `OsuSpriteText` on a text node.
pub fn init_osu_sprite_text(tree: &mut Tree, t: NodeId) {
    tree.set_type_name(t, "OsuSpriteText");
    tree.set_shadow(t, true);
    tree.set_font(t, OsuFont::default_font());
}

/// `FontUsage.With(weight: ...)` of an `OsuFont` font (the family stays; the weight string is the lazer one for it).
pub fn font_with_weight(font: &FontUsage, weight: FontWeight) -> FontUsage {
    let family = font.family.clone().unwrap_or_default();
    FontUsage::new(font.family.as_deref(), font.size, Some(OsuFont::weight_string(&family, weight)), font.italics, font.fixed_width)
}

/// `new OsuTextFlowContainer(cp => cp.Font = font)`: the flow and the default font of its text.
pub fn add_osu_text_flow(tree: &mut Tree, parent: NodeId) -> TextFlow {
    tree.add_text_flow(parent, "OsuTextFlowContainer")
}

/// `TextFlowContainer.AddText(text, ...)` with `OsuTextFlowContainer.CreateSpriteText` (an `OsuSpriteText`) and a default creation
/// parameter `font`; `font_weight` is the `creationParameters` `cp.Font = cp.Font.With(weight: ...)` when given.
pub fn osu_text_flow_add_text(tree: &mut Tree, flow: TextFlow, text: &str, default_font: &FontUsage, font_weight: Option<FontWeight>) -> Vec<NodeId> {
    let font = default_font.clone();
    tree.text_flow_add_text(flow, "OsuSpriteText", text, &mut |tree, t| {
        init_osu_sprite_text(tree, t);
        let f = match font_weight {
            Some(w) => font_with_weight(&font, w),
            None => font.clone(),
        };
        tree.set_font(t, f);
    })
}
