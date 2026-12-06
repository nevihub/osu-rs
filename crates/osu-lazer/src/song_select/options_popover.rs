//! The popover of the song select footer's Options button: beatmap actions for the selected difficulty and its set.
//!
//! lazer: osu.Game/Screens/Select/FooterButtonOptions.cs, FooterButtonOptions.Popover.cs (the layout, the `OptionButton`, the number keys),
//! osu.Game/Screens/Select/SoloSongSelect.cs GetForwardActions (the items of "For selected difficulty"),
//! osu.Game/Graphics/UserInterface/OsuButton.cs (the button's hover, click flash and press scale, the dimmed look of a disabled one)
//!
//! Which items do something is `OptionsCaps`: lazer shows an item whenever its condition holds (online id above 0, hide allowed) and
//! greys one out only when its button has no action. osu-rs has no editor, no online services, no collections and may not write lazer's
//! database, so those items are built as lazer builds them but disabled (`OsuButton` draws a disabled button `Color4.Gray`, plays the
//! `-select-disabled` sample and ignores the click), as `settings_button_ex` does for a button with no action.
//!
//! shortcut: `SongSelect.GetForwardActions` is the `SoloSongSelect` one only; `ISongSelect` is not modelled, the owner gives the beatmap
//! (`OptionsBeatmap`) and the capabilities. The header context of lazer's `beatmap.BeatmapSet.ToString()` is the owner's text.

use super::footer::Footer;
use super::theme::OverlayColourProvider;
use super::ui::*;
use crate::colour::from_hex;
use crate::hover::{add_hover_sounds, HoverSampleSet, LastHoverPlayback};
use crate::popover::{Popover, PopoverContainer};
use crate::text::{add_osu_sprite_text, add_osu_text_flow, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What the popover needs of the selected beatmap (`BeatmapInfo` and its set).
#[derive(Clone, Debug, PartialEq)]
pub struct OptionsBeatmap {
    /// `beatmap.BeatmapSet.ToString()` ("Artist - Title (Creator)")
    pub set_text: String,
    /// `beatmap.DifficultyName`
    pub difficulty_name: String,
    /// `beatmap.OnlineID`
    pub online_id: i32,
    /// `beatmap.LastPlayed != null`
    pub played: bool,
    /// `beatmaps.CanHide(beatmap)`: hiding it leaves another visible difficulty in the set
    pub can_hide: bool,
}

/// What a click on an item asks the owner to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionsAction {
    /// `ISongSelect.ManageCollections`
    ManageCollections,
    /// `ISongSelect.Delete(beatmapSet)`
    Delete,
    /// `SelectAndRun(beatmap, OnStart)`
    Play,
    /// `Edit(beatmap)`
    Edit,
    /// `beatmapOverlay.FetchAndShowBeatmap(beatmap.OnlineID)`
    Details,
    /// `game.CopyToClipboard(url)`
    CopyLink,
    /// `beatmaps.MarkPlayed(beatmap)`
    MarkAsPlayed,
    /// `beatmaps.MarkNotPlayed(beatmap)`
    RemoveFromPlayed,
    /// `new BeatmapClearScoresDialog(beatmap)`
    ClearScores,
    /// `beatmaps.Hide(beatmap)`
    Hide,
}

/// Which items have an action in this client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OptionsCaps {
    pub manage_collections: bool,
    pub delete: bool,
    pub play: bool,
    pub edit: bool,
    pub details: bool,
    pub copy_link: bool,
    pub mark_played: bool,
    pub clear_scores: bool,
    pub hide: bool,
}

impl OptionsCaps {
    /// Everything off: what a headless run with no owner behind it can do.
    pub const NONE: OptionsCaps = OptionsCaps { manage_collections: false, delete: false, play: false, edit: false, details: false, copy_link: false, mark_played: false, clear_scores: false, hide: false };

    fn has(&self, a: OptionsAction) -> bool {
        match a {
            OptionsAction::ManageCollections => self.manage_collections,
            OptionsAction::Delete => self.delete,
            OptionsAction::Play => self.play,
            OptionsAction::Edit => self.edit,
            OptionsAction::Details => self.details,
            OptionsAction::CopyLink => self.copy_link,
            OptionsAction::MarkAsPlayed | OptionsAction::RemoveFromPlayed => self.mark_played,
            OptionsAction::ClearScores => self.clear_scores,
            OptionsAction::Hide => self.hide,
        }
    }
}

/// One row of the popover's flow.
#[derive(Clone, Debug, PartialEq)]
pub enum OptionItem {
    /// `addHeader(text, context)`
    Header { text: &'static str, context: Option<String> },
    /// `addButton(text, icon, action, colour)`
    Button { text: &'static str, icon: Icon, destructive: bool, action: OptionsAction },
    /// `new Container { RelativeSizeAxes = X, Height = 10 }` (an `OsuMenuItemSpacer`)
    Spacer,
}

/// The `FontAwesome.Solid` icon of an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    None,
    Book,
    Trash,
    Check,
    PencilAlt,
    TimesCircle,
    Eraser,
}

/// lazer: FooterButtonOptions.Popover `load` with `SoloSongSelect.GetForwardActions`: the rows in order.
pub fn items(b: &OptionsBeatmap) -> Vec<OptionItem> {
    let mut v = vec![
        OptionItem::Header { text: "General", context: None },
        OptionItem::Button { text: "Manage collections...", icon: Icon::Book, destructive: false, action: OptionsAction::ManageCollections },
        OptionItem::Header { text: "For all difficulties", context: Some(b.set_text.clone()) },
        OptionItem::Button { text: "Delete", icon: Icon::Trash, destructive: true, action: OptionsAction::Delete },
        OptionItem::Header { text: "For selected difficulty", context: Some(b.difficulty_name.clone()) },
        OptionItem::Button { text: "Play", icon: Icon::Check, destructive: false, action: OptionsAction::Play },
        OptionItem::Button { text: "Edit", icon: Icon::PencilAlt, destructive: false, action: OptionsAction::Edit },
        OptionItem::Spacer,
    ];
    if b.online_id > 0 {
        v.push(OptionItem::Button { text: "Details...", icon: Icon::None, destructive: false, action: OptionsAction::Details });
        v.push(OptionItem::Button { text: "Copy link", icon: Icon::None, destructive: false, action: OptionsAction::CopyLink });
        v.push(OptionItem::Spacer);
    }
    // the collections menu item has child items: "We can't display menus with child items here, so just ignore them."
    if b.played {
        v.push(OptionItem::Button { text: "Remove from played", icon: Icon::TimesCircle, destructive: false, action: OptionsAction::RemoveFromPlayed });
    } else {
        v.push(OptionItem::Button { text: "Mark as played", icon: Icon::TimesCircle, destructive: false, action: OptionsAction::MarkAsPlayed });
    }
    v.push(OptionItem::Button { text: "Clear all local scores", icon: Icon::Eraser, destructive: true, action: OptionsAction::ClearScores });
    if b.can_hide {
        v.push(OptionItem::Button { text: "Hide", icon: Icon::None, destructive: false, action: OptionsAction::Hide });
    }
    v
}

/// A sample the popover made (`UI/overlay-pop-in`, `UI/overlay-pop-out`).
pub type PopoverSample = &'static str;

/// The Options button's popover with everything around it: the game's `PopoverContainer` (the footer sits in its content), the selected
/// beatmap, the focus change `Popover` schedules, the clicks. The host and the oracle slice both drive it.
pub struct OptionsController {
    pub popovers: PopoverContainer,
    beatmap: Option<OptionsBeatmap>,
    /// which items do something
    pub caps: OptionsCaps,
    actions: Rc<RefCell<Vec<OptionsAction>>>,
    /// `ScheduleAfterChildren(() => GetContainingFocusManager()!.ChangeFocus(this))`
    focus: Option<NodeId>,
    glyphs: Glyphs,
    playback: LastHoverPlayback,
}

impl OptionsController {
    /// `new PopoverContainer` under `parent`.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, glyphs: Glyphs, playback: LastHoverPlayback) -> OptionsController {
        let popovers = PopoverContainer::build(tree, input, parent);
        OptionsController { popovers, beatmap: None, caps: OptionsCaps::NONE, actions: Rc::default(), focus: None, glyphs, playback }
    }

    /// lazer: `FooterButtonOptions.beatmapChanged`: the selected beatmap changed, `HidePopover`.
    pub fn set_beatmap(&mut self, tree: &mut Tree, beatmap: Option<OptionsBeatmap>) {
        let key = |b: &Option<OptionsBeatmap>| b.as_ref().map(|b| (b.set_text.clone(), b.difficulty_name.clone()));
        if key(&beatmap) != key(&self.beatmap) {
            self.popovers.hide_popover(tree);
        }
        self.beatmap = beatmap;
    }

    /// Whether the popover is open (visible): it then takes Escape and the number keys.
    pub fn is_open(&self) -> bool {
        self.popovers.current_popover().is_some_and(|p| p.is_visible())
    }

    /// lazer: `FooterButtonOptions.Action`: `if (CurrentTarget == this) this.HidePopover(); else this.ShowPopover();`
    pub fn toggle(&mut self, tree: &mut Tree, input: &mut InputManager, footer: &Footer, samples: &mut Vec<PopoverSample>) {
        let button = footer.options_button();
        if self.popovers.current_target() == Some(button) {
            self.hide(tree, samples);
            return;
        }
        let Some(beatmap) = self.beatmap.clone() else { return };
        let env = OptionsEnv { glyphs: &self.glyphs, provider: footer.provider(), playback: self.playback.clone() };
        let (caps, actions) = (self.caps, self.actions.clone());
        self.popovers.show_popover(tree, button, |tree, parent| build(tree, input, parent, &env, &beatmap, &caps, actions));
        samples.push("UI/overlay-pop-in");
        self.focus = self.popovers.current_popover().map(|p| p.root);
    }

    /// `HidePopover`, with the pop out sample when the popover had been open.
    pub fn hide(&mut self, tree: &mut Tree, samples: &mut Vec<PopoverSample>) {
        let was_opened = self.popovers.current_popover().is_some_and(|p| p.was_opened());
        if self.popovers.hide_popover(tree) && was_opened {
            samples.push("UI/overlay-pop-out");
        }
    }

    /// What the popover container does before the frame's update: a mouse down on the dismiss layer, Escape, the delayed `Hide` of an
    /// item click. Call after the input update; `now` is the input clock.
    pub fn process(&mut self, tree: &mut Tree, now: f64, samples: &mut Vec<PopoverSample>) {
        let was_opened = self.popovers.current_popover().is_some_and(|p| p.was_opened());
        if self.popovers.process_requests(tree, now) && was_opened {
            samples.push("UI/overlay-pop-out");
        }
    }

    /// `PopoverContainer.UpdateAfterChildren` and the focus change; call after the frame's `Tree::update`. Returns the clicked items.
    pub fn after_update(&mut self, tree: &mut Tree, input: &mut InputManager, footer: &mut Footer) -> Vec<OptionsAction> {
        self.popovers.update_after_children(tree);
        tree.update();
        if let Some(n) = self.focus.take() {
            input.change_focus(tree, Some(n));
        }
        footer.set_options_popover_visible(self.is_open());
        std::mem::take(&mut *self.actions.borrow_mut())
    }
}

/// The pieces `build` needs from its surroundings.
pub struct OptionsEnv<'a> {
    pub glyphs: &'a Glyphs,
    pub provider: OverlayColourProvider,
    pub playback: LastHoverPlayback,
}

/// lazer: FooterButtonOptions.GetPopover: `new Popover(this, beatmap)` added to the container's dismiss layer. Clicks on items are
/// appended to `actions`; the popover hides itself 50 ms after one.
pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &OptionsEnv, beatmap: &OptionsBeatmap, caps: &OptionsCaps, actions: Rc<RefCell<Vec<OptionsAction>>>) -> Popover {
    let p = env.provider;
    // OsuPopover.load: `colourProvider?.Background4 ?? colours.GreySeaFoamDarker`; the popover sits in the game's PopoverContainer, which is
    // not under the footer's provider, so it is the colour of lazer's palette
    let popover = Popover::build(tree, parent, "Popover", MarginPadding::all(5.0), from_hex("1e2422"));
    let flow = tree.add(popover.content, Kind::FillFlow);
    tree.set_type_name(flow, "FillFlowContainer");
    tree.set_auto_size_axes(flow, Axes::BOTH);
    tree.set_direction(flow, FillDirection::Vertical);
    tree.set_spacing(flow, v2(3.0, 3.0));
    let mut buttons: Vec<NodeId> = Vec::new();
    let signals = popover.signals.clone();
    for item in items(beatmap) {
        match item {
            OptionItem::Header { text, context } => {
                let tf = add_osu_text_flow(tree, flow);
                tree.set_text_flow_auto_size_axes(tf, Axes::Y);
                tree.set_relative_size_axes(tf.outer, Axes::X);
                tree.set_width(tf.outer, 1.0);
                tree.set_padding(tf.outer, MarginPadding::all(10.0));
                // `OsuFont.Default.With(weight: FontWeight.SemiBold)`
                osu_text_flow_add_text(tree, tf, text, &OsuFont::default_font(), Some(FontWeight::SemiBold));
                if let Some(c) = context {
                    tree.text_flow_new_line(tf, false);
                    let nodes = osu_text_flow_add_text(tree, tf, &c, &font(Typeface::Torus, 13.0, FontWeight::Regular), None);
                    for n in nodes {
                        tree.set_colour(n, col(p.content2()));
                    }
                }
            }
            OptionItem::Spacer => {
                let s = tree.add(flow, Kind::Container);
                tree.set_relative_size_axes(s, Axes::X);
                tree.set_width(s, 1.0);
                tree.set_height(s, 10.0);
            }
            OptionItem::Button { text, icon, destructive, action } => {
                let glyph = match icon {
                    Icon::None => None,
                    Icon::Book => env.glyphs.book.clone(),
                    Icon::Trash => env.glyphs.trash.clone(),
                    Icon::Check => env.glyphs.check.clone(),
                    Icon::PencilAlt => env.glyphs.pencil_alt.clone(),
                    Icon::TimesCircle => env.glyphs.times_circle.clone(),
                    Icon::Eraser => env.glyphs.eraser.clone(),
                };
                let colour = destructive.then(|| from_hex("ff6666"));
                let enabled = caps.has(action);
                let on_click = {
                    let (actions, signals) = (actions.clone(), signals.clone());
                    Rc::new(move |now: f64| {
                        // `Scheduler.AddDelayed(Hide, 50); action?.Invoke()`
                        signals.hide_at.set(Some(now + 50.0));
                        actions.borrow_mut().push(action);
                    })
                };
                let b = option_button(tree, input, flow, text, glyph, colour, p.background3(), enabled, env.playback.clone(), on_click);
                buttons.push(b);
            }
        }
    }
    // FooterButtonOptions.Popover.OnKeyDown: Number1 to Number9 click the nth option button (not with Ctrl, which the toolbar's ruleset selector uses)
    let keys: Vec<Key> = (1..=9).map(|n| Key::parse(&format!("Number{n}"))).collect();
    popover.install_handler(input, move |_, ctx, key| {
        if let Some(i) = keys.iter().position(|k| *k == key)
            && let Some(&b) = buttons.get(i)
        {
            ctx.trigger(b, EventKind::Click { button: MouseButton::Left, down_position: None });
            return true;
        }
        false
    });
    popover
}

/// `OptionButton : OsuButton` (265 x 50, a 10 radius, the icon at x 15 and the text at x 40).
#[allow(clippy::too_many_arguments)]
fn option_button(
    tree: &mut Tree,
    input: &mut InputManager,
    parent: NodeId,
    label: &str,
    icon: Option<Texture>,
    text_colour: Option<Color4>,
    background: Color4,
    enabled: bool,
    playback: LastHoverPlayback,
    on_click: Rc<dyn Fn(f64)>,
) -> NodeId {
    let root = named(tree, parent, "OptionButton");
    tree.set_size(root, v2(265.0, 50.0));
    if !enabled {
        // OsuButton: `Colour = Enabled.Value ? Color4.White : Color4.Gray`
        tree.set_colour(root, col(Color4::new(0.501_960_8, 0.501_960_8, 0.501_960_8, 1.0)));
    }
    let content = tree.add(root, Kind::Container);
    tree.set_anchor(content, Anchor::CENTRE);
    tree.set_origin(content, Anchor::CENTRE);
    tree.set_masking(content, true);
    tree.set_corner_radius(content, 10.0);
    tree.set_relative_size_axes(content, Axes::BOTH);
    tree.set_width(content, 1.0);
    tree.set_height(content, 1.0);
    // Background (Depth = float.MaxValue), Hover (MinValue), SpriteText (-1), flashLayer (MinValue), then the icon added by OptionButton.load
    let bg = fill_box(tree, content);
    tree.set_anchor(bg, Anchor::CENTRE);
    tree.set_origin(bg, Anchor::CENTRE);
    tree.set_colour(bg, col(background));
    tree.change_child_depth(bg, f32::MAX);
    let hover = fill_box(tree, content);
    tree.set_anchor(hover, Anchor::CENTRE);
    tree.set_origin(hover, Anchor::CENTRE);
    tree.set_alpha(hover, 0.0);
    tree.set_colour(hover, col(Color4::WHITE));
    tree.set_blending(hover, BlendingParameters::ADDITIVE);
    tree.change_child_depth(hover, f32::MIN);
    let t = add_osu_sprite_text(tree, content);
    tree.set_text(t, label);
    tree.set_anchor(t, Anchor::CENTRE_LEFT);
    tree.set_origin(t, Anchor::CENTRE_LEFT);
    tree.set_x(t, 40.0);
    tree.set_colour(t, col(text_colour.unwrap_or(Color4::WHITE)));
    tree.change_child_depth(t, -1.0);
    let flash = fill_box(tree, content);
    tree.set_blending(flash, BlendingParameters::ADDITIVE);
    tree.set_colour(flash, col(Color4::new(1.0, 1.0, 1.0, 0.5)));
    tree.set_alpha(flash, 0.0);
    tree.change_child_depth(flash, f32::MIN);
    let ic = sprite_icon(tree, content, icon, 17.0);
    tree.set_anchor(ic, Anchor::CENTRE_LEFT);
    tree.set_origin(ic, Anchor::CENTRE_LEFT);
    tree.set_x(ic, 15.0);
    tree.set_colour(ic, col(text_colour.unwrap_or(Color4::WHITE)));
    add_hover_sounds(tree, input, root, HoverSampleSet::Button, true, playback, Rc::new(Cell::new(enabled)));
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    input.set_handler(
        root,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            EventKind::Hover => {
                if enabled {
                    // `Hover.FadeTo(0.2f, 40, Easing.OutQuint).Then().FadeTo(HoverLayerFinalAlpha, 800, Easing.OutQuint)`
                    let s = tree.apply_op(hover, Op::FadeTo { alpha: 0.2, duration: 40.0, easing: Easing::OutQuint });
                    let s = tree.seq_then(s, 0.0);
                    tree.seq_append_op(s, Op::FadeTo { alpha: 0.1, duration: 800.0, easing: Easing::OutQuint });
                }
                false
            }
            EventKind::HoverLost => {
                tree.apply_op(hover, Op::FadeOut { duration: 800.0, easing: Easing::OutQuint });
                false
            }
            EventKind::MouseDown { .. } => {
                tree.apply_op(content, Op::ScaleTo { scale: v2(0.9, 0.9), duration: 4000.0, easing: Easing::OutQuint });
                false
            }
            EventKind::MouseUp { .. } => {
                tree.apply_op(content, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 1000.0, easing: Easing::OutElastic });
                false
            }
            EventKind::Click { button: MouseButton::Left, .. } => {
                if enabled {
                    tree.apply_op(flash, Op::FadeOutFromOne { duration: 500.0, easing: Easing::OutQuint });
                    on_click(ev.time);
                }
                true
            }
            _ => false,
        }),
    );
    root
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beatmap(online_id: i32, played: bool, can_hide: bool) -> OptionsBeatmap {
        OptionsBeatmap { set_text: "Artist - Title (Mapper)".into(), difficulty_name: "Hard".into(), online_id, played, can_hide }
    }

    fn labels(v: &[OptionItem]) -> Vec<&'static str> {
        v.iter()
            .map(|i| match i {
                OptionItem::Header { text, .. } | OptionItem::Button { text, .. } => *text,
                OptionItem::Spacer => "--",
            })
            .collect()
    }

    /// PROVEN (the oracle's `song-select-options` dump of linear.osu, online id above 0, never played, one difficulty): the rows of
    /// the flow in order.
    #[test]
    fn rows_of_an_online_map_never_played() {
        assert_eq!(
            labels(&items(&beatmap(5, false, false))),
            ["General", "Manage collections...", "For all difficulties", "Delete", "For selected difficulty", "Play", "Edit", "--", "Details...", "Copy link", "--", "Mark as played", "Clear all local scores"]
        );
    }

    /// STRONG (SoloSongSelect.GetForwardActions): no online id drops the details and link rows and one spacer; a played map offers
    /// "Remove from played"; a hideable difficulty adds "Hide".
    #[test]
    fn rows_of_a_local_map_played_and_hideable() {
        assert_eq!(
            labels(&items(&beatmap(-1, true, true))),
            ["General", "Manage collections...", "For all difficulties", "Delete", "For selected difficulty", "Play", "Edit", "--", "Remove from played", "Clear all local scores", "Hide"]
        );
    }
}
