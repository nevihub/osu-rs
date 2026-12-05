//! `PanelGroup` and its subclasses: the carousel panel of a group header (title, the count of what is in it, the chevron when expanded).
//!
//! lazer: osu.Game/Screens/Select/PanelGroup.cs PanelGroup
//! lazer: osu.Game/Screens/Select/PanelGroupStarDifficulty.cs, PanelGroupRankDisplay.cs, PanelGroupRankedStatus.cs
//!
//! The four classes build the same tree and differ in the colours `PrepareForUse` gives them, so one type holds them, styled by the
//! group's `GroupKind`.

use super::data::OnlineStatus;
use super::grouping::{GroupDef, GroupKind, ScoreRank};
use super::panel::*;
use super::ui::*;
use crate::colour::{darken, from_hex};
use osu_ui::*;

/// lazer: PanelGroup.HEIGHT
pub const HEIGHT: f32 = super::carousel::GROUP_HEIGHT;

/// What `PrepareForUse` colours.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Style {
    kind: GroupKind,
}

pub struct GroupPanel {
    pub core: PanelCore,
    icon_container: NodeId,
    chevron: NodeId,
    background_border: NodeId,
    content_background: NodeId,
    triangles: NodeId,
    glow: NodeId,
    title: NodeId,
    count_pill: NodeId,
    count_text: NodeId,
    count: u32,
    style: Option<Style>,
    /// `Expanded.Value` as the last `onExpanded` saw it
    expanded_applied: bool,
}

/// lazer: OsuColour.ForRank
pub(crate) fn rank_colour(rank: ScoreRank) -> Color4 {
    from_hex(match rank {
        ScoreRank::XH | ScoreRank::X => "de31ae",
        ScoreRank::SH | ScoreRank::S => "02b5c3",
        ScoreRank::A => "88da20",
        ScoreRank::B => "e3b130",
        ScoreRank::C => "ff8e5d",
        ScoreRank::D => "ff5a5a",
        ScoreRank::F => "3f3f3f",
    })
}

/// lazer: DrawableRank.GetRankLetterColour
pub(crate) fn rank_letter_colour(rank: ScoreRank) -> ColourInfo {
    match rank {
        ScoreRank::XH | ScoreRank::SH => gradient_v(Color4::WHITE, from_hex("afdff0")),
        ScoreRank::X | ScoreRank::S => gradient_v(from_hex("ffe7a8"), from_hex("ffb800")),
        ScoreRank::A => ColourInfo::from_color4(from_hex("275227")),
        ScoreRank::B => ColourInfo::from_color4(from_hex("553a2b")),
        ScoreRank::C => ColourInfo::from_color4(from_hex("593b2e")),
        ScoreRank::D => ColourInfo::from_color4(from_hex("562d2d")),
        ScoreRank::F => ColourInfo::from_color4(from_hex("ffffff")),
    }
}

impl GroupPanel {
    // lazer: PanelGroup..ctor, load (the three subclasses build the same tree)
    pub fn new(tree: &mut Tree, input: &mut InputManager, env: &PanelEnv, parent: NodeId, id: u32, now: f64) -> GroupPanel {
        let core = PanelCore::new(tree, input, env, parent, id, "PanelGroup", PanelKind::Group, HEIGHT, 0.0);
        let provider = env.provider;

        // Icon = iconContainer { AlwaysPresent, RelativeSizeAxes = Y, Alpha = 0, Child = chevron }
        let icon_container = tree.add(core.icon_container, Kind::Container);
        tree.set_relative_size_axes(icon_container, Axes::Y);
        tree.set_always_present(icon_container, true);
        tree.set_alpha(icon_container, 0.0);
        let chevron = sprite_icon(tree, icon_container, env.glyphs.chevron_down.clone(), 12.0);
        tree.set_anchor(chevron, Anchor::CENTRE);
        tree.set_origin(chevron, Anchor::CENTRE);
        tree.set_colour(chevron, ColourInfo::from_color4(provider.background3()));

        // Background = new Box { Colour = Highlight1 }
        let background_border = fill_box(tree, core.background_container);
        tree.set_colour(background_border, ColourInfo::from_color4(provider.highlight1()));

        let content_background = fill_box(tree, core.content);
        tree.set_colour(content_background, ColourInfo::from_color4(provider.background5()));
        let triangles = tree.add(core.content, Kind::Triangles);
        tree.set_relative_size_axes(triangles, Axes::BOTH);
        {
            let st = tree.triangles_mut(triangles);
            st.thickness = 0.02;
            st.spawn_ratio = 0.6;
        }
        tree.set_triangles_rng(triangles, Box::new(crate::rng::next_single));
        tree.set_colour(triangles, gradient_h(provider.background6(), provider.background5()));
        let glow = fill_box(tree, core.content);
        tree.set_width(glow, 0.5);
        tree.set_colour(glow, gradient_h(provider.highlight1(), with_alpha(provider.highlight1(), 0.0)));

        let title = text(tree, core.content, "", font(Typeface::Torus, 22.0, FontWeight::Bold));
        tree.set_anchor(title, Anchor::CENTRE_LEFT);
        tree.set_origin(title, Anchor::CENTRE_LEFT);
        tree.set_x(title, 10.0);

        let count_pill = tree.add(core.content, Kind::Container);
        tree.set_type_name(count_pill, "CircularContainer");
        tree.set_anchor(count_pill, Anchor::CENTRE_RIGHT);
        tree.set_origin(count_pill, Anchor::CENTRE_RIGHT);
        tree.set_size(count_pill, v2(50.0, 14.0));
        tree.set_margin(count_pill, MarginPadding { right: 30.0, ..MarginPadding::default() });
        tree.set_masking(count_pill, true);
        env.circulars.add(count_pill);
        let pill_bg = fill_box(tree, count_pill);
        tree.set_colour(pill_bg, ColourInfo::from_color4(black_a(0.7)));
        let count_text = text(tree, count_pill, "", font(Typeface::Torus, 14.0, FontWeight::Bold));
        tree.set_anchor(count_text, Anchor::CENTRE);
        tree.set_origin(count_text, Anchor::CENTRE);

        let mut p = GroupPanel {
            core,
            icon_container,
            chevron,
            background_border,
            content_background,
            triangles,
            glow,
            title,
            count_pill,
            count_text,
            count: 0,
            style: None,
            expanded_applied: false,
        };
        p.core.set_accent(tree, now, Some(provider.highlight1()));
        PanelCore::keep_updating(tree, p.core.root);
        p.core.load_complete(tree, now);
        // LoadComplete: Expanded.BindValueChanged(_ => onExpanded(), true)
        p.on_expanded(tree);
        p
    }

    /// `PrepareForUse`: the title, the count and the colours of the group's class.
    pub fn prepare(&mut self, tree: &mut Tree, now: f64, depth_layer: i32, def: &GroupDef, nested: u32) {
        self.core.prepare_for_use(tree, now, depth_layer);
        tree.set_text(self.title, &def.title);
        self.count = nested;
        tree.set_text_fmt(self.count_text, format_args!("{}", group_digits(nested)));
        self.apply_style(tree, now, def.kind);
        self.on_expanded(tree);
    }

    /// The count of a group item changed (a new pass over the same group).
    pub fn set_count(&mut self, tree: &mut Tree, nested: u32) {
        if self.count == nested {
            return;
        }
        self.count = nested;
        tree.set_text_fmt(self.count_text, format_args!("{}", group_digits(nested)));
    }

    fn apply_style(&mut self, tree: &mut Tree, now: f64, kind: GroupKind) {
        let provider = self.core.provider();
        if self.style == Some(Style { kind }) {
            return;
        }
        self.style = Some(Style { kind });
        // (accent, content background, glow, triangles, chevron, title) of the class
        let (accent, content, tri, chevron, title): (Color4, Color4, ColourInfo, Color4, ColourInfo) = match kind {
            GroupKind::Plain => {
                let h = provider.highlight1();
                (h, provider.background5(), gradient_h(provider.background6(), provider.background5()), provider.background3(), ColourInfo::from_color4(Color4::WHITE))
            }
            GroupKind::Stars(star) => {
                let c = if star >= 9 { crate::colour::from_hex("333333") } else { super::theme::for_star_difficulty(star as f64) };
                let tri = if star >= 8 { gradient_h(c, darken(c, 0.2)) } else { gradient_h(darken(c, 0.6), darken(c, 0.8)) };
                (c, darken(c, 1.0), tri, if star >= 7 { provider.content1() } else { provider.background5() }, ColourInfo::from_color4(provider.content1()))
            }
            GroupKind::Rank(rank) => {
                let c = rank_colour(rank);
                let (title, chevron) = match rank {
                    ScoreRank::F => (rank_letter_colour(rank), provider.content1()),
                    ScoreRank::SH | ScoreRank::XH | ScoreRank::X | ScoreRank::S => (rank_letter_colour(rank), provider.background5()),
                    _ => (ColourInfo::from_color4(Color4::WHITE), provider.background5()),
                };
                (c, darken(c, 1.0), gradient_h(darken(c, 0.6), darken(c, 0.8)), chevron, title)
            }
            GroupKind::Status(status) => {
                // the colour `ForBeatmapSetOnlineStatus` returns for graveyard is pitch black: a grey is used instead
                let (c, chevron) = if status == OnlineStatus::Graveyard {
                    (from_hex("555555"), Color4::WHITE)
                } else {
                    (super::widgets::status_colour(status), provider.background5())
                };
                (c, darken(c, 1.0), gradient_h(darken(c, 0.6), darken(c, 0.8)), chevron, ColourInfo::from_color4(Color4::WHITE))
            }
        };
        self.core.set_accent(tree, now, Some(accent));
        tree.set_colour(self.background_border, ColourInfo::from_color4(accent));
        tree.set_colour(self.content_background, ColourInfo::from_color4(content));
        tree.set_colour(self.glow, gradient_h(accent, with_alpha(accent, 0.0)));
        tree.set_colour(self.triangles, tri);
        tree.set_colour(self.chevron, ColourInfo::from_color4(chevron));
        tree.set_colour(self.title, title);
    }

    pub fn set_expanded(&mut self, tree: &mut Tree, now: f64, v: bool) {
        let before = self.core.expanded;
        self.core.set_expanded(tree, now, v);
        if before != v {
            self.on_expanded(tree);
        }
    }

    /// `onExpanded` of the four classes (`PanelGroup` also changes the triangles' colour)
    fn on_expanded(&mut self, tree: &mut Tree) {
        const DURATION: f64 = 500.0;
        let expanded = self.core.expanded;
        self.expanded_applied = expanded;
        let provider = self.core.provider();
        tree.apply_op(self.icon_container, Op::ResizeWidthTo { width: if expanded { 20.0 } else { 5.0 }, duration: DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.icon_container, Op::FadeTo { alpha: if expanded { 1.0 } else { 0.0 }, duration: DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.glow, Op::FadeTo { alpha: if expanded { 0.4 } else { 0.0 }, duration: DURATION, easing: Easing::OutQuint });
        if self.style.is_none_or(|s| s.kind == GroupKind::Plain) {
            let h = provider.highlight1();
            let colour = if expanded { gradient_h(with_alpha(h, 0.25), with_alpha(h, 0.0)) } else { gradient_h(provider.background6(), provider.background5()) };
            tree.apply_op(self.triangles, Op::FadeColour { colour, duration: DURATION, easing: Easing::OutQuint });
        }
    }

    /// `PanelGroup.UpdateAfterChildren`: the count pill stays where it is on the screen whatever the panel's X offset.
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        self.core.update(tree, now);
        let x = -tree.node(self.core.top_level).position.x;
        if tree.node(self.count_pill).position.x != x {
            tree.set_x(self.count_pill, x);
        }
    }
}

/// `ToString("N0")`: digits grouped in threes with a comma
pub(crate) fn group_digits(n: impl Into<u64>) -> String {
    let n: u64 = n.into();
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::group_digits;

    #[test]
    fn n0_formats_with_commas() {
        assert_eq!(group_digits(0u32), "0");
        assert_eq!(group_digits(999u32), "999");
        assert_eq!(group_digits(1000u32), "1,000");
        assert_eq!(group_digits(1_234_567u32), "1,234,567");
    }
}
