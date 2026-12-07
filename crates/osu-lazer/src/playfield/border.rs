//! `PlayfieldBorder`: eight white lines in the corners of the playfield, as long as `OsuRulesetSetting.PlayfieldBorderStyle` says.
//!
//! lazer: osu.Game/Rulesets/UI/PlayfieldBorder.cs, osu.Game/Rulesets/UI/PlayfieldBorderStyle.cs, and OsuPlayfield's `borderContainer`
//! (`ApplyCircleSizeToPlayfieldBorder`: padding `OBJECT_RADIUS * -CalculateScaleFromCircleSize(CS, true)`).

use osu_ui::*;

const FADE_DURATION: f64 = 500.0;
const CORNER_LENGTH: f32 = 0.05;
const CORNER_THICKNESS: f32 = 2.0;

/// `PlayfieldBorderStyle`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayfieldBorderStyle {
    None,
    Corners,
    Full,
}

impl PlayfieldBorderStyle {
    /// The index of the setting's dropdown (None, Corners, Full); more than the last is Full.
    pub fn from_index(i: usize) -> Self {
        match i {
            0 => Self::None,
            1 => Self::Corners,
            _ => Self::Full,
        }
    }
}

pub struct PlayfieldBorder {
    pub root: NodeId,
    /// the four horizontal lines, then the four vertical ones, as `PlayfieldBorder`'s children
    lines: [NodeId; 8],
    style: Option<PlayfieldBorderStyle>,
}

impl PlayfieldBorder {
    /// `new PlayfieldBorder { RelativeSizeAxes = Both }` in `container` (`borderContainer`), which gets the circle size's padding.
    pub fn add(tree: &mut Tree, container: NodeId, circle_size: f32) -> PlayfieldBorder {
        // lazer: OsuPlayfield.ApplyCircleSizeToPlayfieldBorder
        let pad = osu_core::OBJECT_RADIUS * -osu_core::calculate_scale_from_circle_size(circle_size, true);
        tree.set_padding(container, MarginPadding::all(pad));
        let root = tree.add(container, Kind::Container);
        tree.set_type_name(root, "PlayfieldBorder");
        tree.set_relative_size_axes(root, Axes::BOTH);
        let anchors = [Anchor::TOP_LEFT, Anchor::TOP_RIGHT, Anchor::BOTTOM_LEFT, Anchor::BOTTOM_RIGHT];
        let mut lines = [root; 8];
        for (i, slot) in lines.iter_mut().enumerate() {
            let line = tree.add(root, Kind::Box);
            tree.set_colour(line, ColourInfo::from_color4(Color4::WHITE));
            tree.set_anchor(line, anchors[i % 4]);
            tree.set_origin(line, anchors[i % 4]);
            if i < 4 {
                // `Direction.Horizontal`: `RelativeSizeAxes = X`, `Size = (0, 2)`
                tree.set_relative_size_axes(line, Axes::X);
                tree.set_size(line, v2(0.0, CORNER_THICKNESS));
            } else {
                tree.set_relative_size_axes(line, Axes::Y);
                tree.set_size(line, v2(CORNER_THICKNESS, 0.0));
            }
            *slot = line;
        }
        PlayfieldBorder { root, lines, style: None }
    }

    /// `updateStyle`: the lines grow to their length and the border fades in or out over 500 ms (OutQuint). The same style again does
    /// nothing. The first call is `LoadComplete`'s `BindValueChanged(updateStyle, true)`.
    // lazer: PlayfieldBorder.updateStyle
    pub fn set_style(&mut self, tree: &mut Tree, style: PlayfieldBorderStyle) {
        if self.style == Some(style) {
            return;
        }
        self.style = Some(style);
        let (alpha, length) = match style {
            PlayfieldBorderStyle::None => (0.0, 0.0),
            PlayfieldBorderStyle::Corners => (1.0, CORNER_LENGTH),
            PlayfieldBorderStyle::Full => (1.0, 0.5),
        };
        tree.apply_op(self.root, Op::FadeTo { alpha, duration: FADE_DURATION, easing: Easing::OutQuint });
        for (i, &line) in self.lines.iter().enumerate() {
            if i < 4 {
                tree.apply_op(line, Op::ResizeWidthTo { width: length, duration: FADE_DURATION, easing: Easing::OutQuint });
            } else {
                tree.apply_op(line, Op::ResizeHeightTo { height: length, duration: FADE_DURATION, easing: Easing::OutQuint });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree_with_clock() -> (Tree, ClockId, NodeId) {
        let mut tree = Tree::new();
        let clock = tree.add_clock(0.0);
        let root = tree.root();
        tree.set_size(root, v2(512.0, 384.0));
        let host = tree.add(root, Kind::Container);
        tree.set_clock(host, Some(clock));
        tree.set_relative_size_axes(host, Axes::BOTH);
        (tree, clock, host)
    }

    /// lazer: PlayfieldBorder.updateStyle: `None` shows nothing, `Corners` lines of 0.05, `Full` lines of 0.5, grown over 500 ms.
    #[test]
    fn style_sets_line_length_and_alpha() {
        let (mut tree, clock, host) = tree_with_clock();
        let mut border = PlayfieldBorder::add(&mut tree, host, 4.0);
        border.set_style(&mut tree, PlayfieldBorderStyle::None);
        tree.update();
        assert!(border.lines[..4].iter().all(|&l| tree.node(l).size.x == 0.0) && border.lines[4..].iter().all(|&l| tree.node(l).size.y == 0.0));
        border.set_style(&mut tree, PlayfieldBorderStyle::Corners);
        tree.set_clock_time(clock, 600.0);
        tree.update();
        assert_eq!(tree.node(border.root).alpha, 1.0);
        assert!(border.lines[..4].iter().all(|&l| (tree.node(l).size.x - 0.05).abs() < 1e-6));
        assert!(border.lines[4..].iter().all(|&l| (tree.node(l).size.y - 0.05).abs() < 1e-6));
        assert_eq!(tree.node(border.lines[0]).size.y, 2.0);
        border.set_style(&mut tree, PlayfieldBorderStyle::Full);
        tree.set_clock_time(clock, 1200.0);
        tree.update();
        assert!(border.lines[..4].iter().all(|&l| (tree.node(l).size.x - 0.5).abs() < 1e-6));
        border.set_style(&mut tree, PlayfieldBorderStyle::None);
        // (once the root is at alpha 0 the framework stops updating the lines, so only the fade is checked)
        tree.set_clock_time(clock, 1800.0);
        tree.update();
        assert_eq!(tree.node(border.root).alpha, 0.0);
    }

    /// lazer: OsuPlayfield.ApplyCircleSizeToPlayfieldBorder: the container grows by an object radius on every side.
    #[test]
    fn container_is_padded_by_a_radius() {
        let (mut tree, _, host) = tree_with_clock();
        PlayfieldBorder::add(&mut tree, host, 4.0);
        let radius = osu_core::OBJECT_RADIUS * osu_core::calculate_scale_from_circle_size(4.0, true);
        assert_eq!(tree.node(host).padding.left, -radius);
        assert_eq!(tree.node(host).padding.bottom, -radius);
    }
}
