//! `BeatmapMetadataWedge`: the Details tab of the details area (creator, source, genre, language, submitted, ranked, user and mapper tags).
//!
//! lazer: osu.Game/Screens/Select/BeatmapMetadataWedge.cs, BeatmapMetadataWedge.MetadataDisplay.cs, BeatmapMetadataWedge.TagsLine.cs,
//! osu.Game/Graphics/Containers/OsuHoverContainer.cs, osu.Game/Graphics/DrawableDate.cs
//!
//! Offline, lazer's online lookup completes with no result: the genre and language show "-", the success rate, user rating, rating spread and
//! fail/retry wedges stay hidden (`Alpha 0`, they need an online beatmap) and the user tags show when the local database has some. PROVEN by
//! the oracle's `song-select-details` script (`reference/golden/ui/events/song-select-details.json`).
//!
//! shortcut: the two hidden online wedges (`ratingsWedge`, `failRetryWedge`) are built as empty shells (their wrapper, container and background):
//! their children (the graphs and rating bars) never show without an online beatmap. Upgrade with the online data.
//! shortcut: the "..." overflow button of a `TagsLine` highlights and flashes but opens no popover (`TagsOverflowPopover`); the hidden tags are
//! not listed anywhere. Upgrade when the screen hosts a popover for it.

use super::details::DetailsEvent;
use super::filter_control::{rel, wedge_background};
use super::humanize;
use super::screen::{shear_aligning_wrapper, update_shear_aligning, Env, SHEAR};
use super::ui::{col, font, named};
use super::wedge::WEDGE_CONTENT_MARGIN;
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::results::util::class;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// lazer: BeatmapMetadataWedge `transition_duration`
const TRANSITION_DURATION: f64 = 300.0;
/// `OsuFont.Style.Caption1` (Torus 14 Regular)
fn caption1(weight: FontWeight) -> FontUsage {
    font(Typeface::Torus, 14.0, weight)
}

/// What the wedge shows of the selected difficulty (`BeatmapMetadata` and `BeatmapSetInfo`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MetadataData {
    /// `Author.Username`
    pub creator: String,
    pub source: String,
    /// `Tags` (space separated)
    pub tags: String,
    /// `UserTags`
    pub user_tags: Vec<String>,
    /// `DateSubmitted` / `DateRanked` (ms since 1970)
    pub submitted_ms: Option<i64>,
    pub ranked_ms: Option<i64>,
    /// `BeatmapSetInfo.OnlineID` (`< 0` completes offline lookup synchronously; `>= 0` shows spinner until lookup completes)
    pub online_id: i32,
}

#[derive(Clone)]
enum LinkAction {
    Search(String),
    UserProfile(String),
}

type Sink = Rc<RefCell<Vec<DetailsEvent>>>;

/// `OsuHoverContainer` with `IdleColour = idle` and the default (yellow) hover colour: `[HoverClickSounds, content]`. Returns the container
/// and its content. `on_click` runs on a left click (`ClickableContainer.OnClick`).
fn hover_container(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, idle: Color4, on_click: Box<dyn Fn()>) -> (NodeId, NodeId) {
    let root = named(tree, parent, "OsuHoverContainer");
    tree.set_auto_size_axes(root, Axes::BOTH);
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.hover_playback.clone(), Rc::new(Cell::new(true)));
    let content = tree.add(root, Kind::Container);
    tree.set_auto_size_axes(content, Axes::BOTH);
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    // OsuColour.Yellow
    let hover = crate::colour::from_hex("ffdd55");
    let hovered = Rc::new(Cell::new(false));
    input.set_handler(
        root,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            EventKind::Hover => {
                if hovered.get() {
                    return false;
                }
                hovered.set(true);
                tree.apply_op(content, Op::FadeColour { colour: col(hover), duration: 500.0, easing: Easing::OutQuint });
                true
            }
            EventKind::HoverLost => {
                if hovered.get() {
                    hovered.set(false);
                    tree.apply_op(content, Op::FadeColour { colour: col(idle), duration: 500.0, easing: Easing::OutQuint });
                }
                false
            }
            EventKind::Click { button: MouseButton::Left, .. } => {
                on_click();
                true
            }
            _ => false,
        }),
    );
    (root, content)
}

/// lazer: BeatmapMetadataWedge.TagsLine
struct TagsLine {
    root: NodeId,
    tags: Vec<String>,
    /// the tag containers in order, then the overflow button
    children: Vec<NodeId>,
    overflow: Option<NodeId>,
    /// frames until the flow has laid the freshly made tags out (`UpdateAfterChildren` runs after the flow's layout)
    wait: u8,
    last_width: f32,
    /// how a clicked tag becomes a search text
    query: fn(&str) -> String,
}

impl TagsLine {
    fn new(tree: &mut Tree, parent: NodeId, query: fn(&str) -> String) -> TagsLine {
        let root = tree.add(parent, Kind::FillFlow);
        tree.set_type_name(root, "TagsLine");
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_direction(root, FillDirection::Horizontal);
        tree.set_spacing(root, v2(4.0, 0.0));
        let mut t = TagsLine { root, tags: Vec::new(), children: Vec::new(), overflow: None, wait: 0, last_width: -1.0, query };
        let _ = &mut t;
        t
    }

    /// `Tags = tags` (`updateTags`): new containers for the tags and a new overflow button.
    fn set_tags(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, sink: &Sink, tags: &[String]) {
        for c in self.children.drain(..) {
            tree.remove(c);
        }
        self.tags = tags.to_vec();
        let p = env.provider;
        for t in tags {
            let query = (self.query)(t);
            let sink = sink.clone();
            let (c, content) = hover_container(tree, input, self.root, env, p.light2(), Box::new(move || sink.borrow_mut().push(DetailsEvent::AddToSearch(query.clone()))));
            tree.set_colour(content, col(p.light2()));
            tree.set_always_present(c, true);
            tree.set_alpha(c, 0.0);
            let txt = crate::hud::util::osu_text(tree, content, t, caption1(FontWeight::Regular));
            let _ = txt;
            self.children.push(c);
        }
        let button = overflow_button(tree, input, self.root, env);
        tree.set_alpha(button, 0.0);
        self.children.push(button);
        self.overflow = Some(button);
        self.wait = 2;
        self.last_width = -1.0;
    }

    /// lazer: TagsLine.updateLayout, run when the line's draw size changed.
    fn update(&mut self, tree: &mut Tree) {
        let Some(button) = self.overflow else { return };
        if self.tags.is_empty() {
            return;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        let width = tree.draw_size(self.root).x;
        if width == self.last_width {
            return;
        }
        self.last_width = width;
        let limit = width - tree.draw_size(button).x - 5.0;
        let mut shown = 0;
        for &c in &self.children {
            if c == button {
                continue;
            }
            if tree.node(c).position.x + tree.draw_size(c).x < limit {
                tree.set_always_present(c, true);
                tree.set_alpha(c, 1.0);
                shown += 1;
            } else {
                tree.set_always_present(c, false);
                tree.set_alpha(c, 0.0);
            }
        }
        tree.set_alpha(button, if shown < self.tags.len() { 1.0 } else { 0.0 });
    }
}

/// lazer: TagsLine.TagsOverflowButton
fn overflow_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env) -> NodeId {
    let p = env.provider;
    let root = named(tree, parent, "TagsOverflowButton");
    tree.set_size(root, v2(14.0, 14.0));
    tree.set_corner_radius(root, 1.5);
    tree.set_masking(root, true);
    let bx = super::ui::fill_box(tree, root);
    tree.set_colour(bx, col(p.light1()));
    let text = crate::hud::util::osu_text(tree, root, "...", caption1(FontWeight::Bold));
    tree.set_y(text, -2.0);
    tree.set_anchor(text, Anchor::TOP_CENTRE);
    tree.set_origin(text, Anchor::TOP_CENTRE);
    tree.set_colour(text, col(p.background4()));
    add_hover_sounds(tree, input, root, HoverSampleSet::Default, true, env.hover_playback.clone(), Rc::new(Cell::new(true)));
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let (light1, content2, content1) = (p.light1(), p.content2(), p.content1());
    input.set_handler(
        root,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            EventKind::Hover => {
                tree.apply_op(bx, Op::FadeColour { colour: col(content2), duration: 300.0, easing: Easing::OutQuint });
                true
            }
            EventKind::HoverLost => {
                tree.apply_op(bx, Op::FadeColour { colour: col(light1), duration: 300.0, easing: Easing::OutQuint });
                false
            }
            EventKind::Click { .. } => {
                tree.apply_op(bx, Op::FlashColour { colour: col(content1), duration: 300.0, easing: Easing::OutQuint });
                true
            }
            _ => false,
        }),
    );
    root
}

/// lazer: BeatmapMetadataWedge.MetadataDisplay
struct MetadataDisplay {
    root: NodeId,
    container: NodeId,
    content_text: NodeId,
    link: NodeId,
    link_content: NodeId,
    link_text: NodeId,
    date: NodeId,
    tags: TagsLine,
    loading: NodeId,
    action: Rc<RefCell<Option<LinkAction>>>,
    loaded: bool,
    idle: Color4,
}

impl MetadataDisplay {
    fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env, sink: &Sink, label: &str, tag_query: fn(&str) -> String) -> MetadataDisplay {
        let p = env.provider;
        let root = tree.add(parent, Kind::FillFlow);
        tree.set_type_name(root, "MetadataDisplay");
        rel(tree, root, Axes::X);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_padding(root, MarginPadding { right: 10.0, ..MarginPadding::default() });
        let l = crate::hud::util::osu_text(tree, root, label, caption1(FontWeight::SemiBold));
        tree.set_colour(l, col(p.content1()));
        let container = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(container, Axes::X);
        tree.set_height(container, 14.0);

        let content_text = crate::hud::util::osu_text(tree, container, "", caption1(FontWeight::Regular));
        tree.set_type_name(content_text, "TruncatingSpriteText");
        tree.set_truncate(content_text, true);
        tree.set_relative_size_axes(content_text, Axes::X);
        tree.set_colour(content_text, col(p.content2()));

        let action: Rc<RefCell<Option<LinkAction>>> = Rc::default();
        let a = action.clone();
        let sink2 = sink.clone();
        let (link, link_content) = hover_container(
            tree,
            input,
            container,
            env,
            p.light2(),
            Box::new(move || match a.borrow().clone() {
                Some(LinkAction::Search(s)) => sink2.borrow_mut().push(DetailsEvent::AddToSearch(s)),
                Some(LinkAction::UserProfile(u)) => sink2.borrow_mut().push(DetailsEvent::OpenUserProfile(u)),
                None => {}
            }),
        );
        let link_text = crate::hud::util::osu_text(tree, link_content, "", caption1(FontWeight::Regular));
        tree.set_type_name(link_text, "TruncatingSpriteText");
        tree.set_truncate(link_text, true);

        // `new DrawableDate(default, Caption1.Size, false)`
        let date = crate::hud::util::osu_text(tree, container, &humanize::humanize(humanize::DEFAULT_DATE_MS, humanize::now_ms()), caption1(FontWeight::Regular));
        tree.set_type_name(date, "DrawableDate");

        let tags = TagsLine::new(tree, container, tag_query);

        let loading = crate::results::buttons::loading_spinner(tree, container, 10.0);
        tree.set_anchor(loading, Anchor::TOP_LEFT);
        tree.set_origin(loading, Anchor::TOP_LEFT);
        tree.set_margin(loading, MarginPadding { top: 3.0, ..MarginPadding::default() });

        // the state of a display nothing was set on yet (the oracle's user tags): not loaded (no idle colour, no beat syncer), the date shows
        let _ = (input, sink);
        MetadataDisplay { root, container, content_text, link, link_content, link_text, date, tags, loading, action, loaded: false, idle: p.light2() }
    }

    /// `LoadComplete` of the display's parts (a hidden display is never loaded): the link's idle colour and the spinner's beat syncer.
    fn load(&mut self, tree: &mut Tree) {
        if !self.loaded {
            self.loaded = true;
            tree.set_colour(self.link_content, col(self.idle));
            class(tree, self.loading, "LoadingSpinnerBeatSyncer");
        }
    }

    fn date_hidden(&self, tree: &mut Tree) {
        tree.set_alpha(self.date, 0.0);
    }

    fn clear(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, sink: &Sink) {
        self.load(tree);
        tree.set_text(self.content_text, "");
        tree.set_text(self.link_text, "");
        self.date_hidden(tree);
        self.tags.set_tags(tree, input, env, sink, &[]);
        tree.set_alpha(self.loading, 0.0);
    }

    fn set_text(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, sink: &Sink, text: &str) {
        self.clear(tree, input, env, sink);
        tree.set_text(self.content_text, text);
    }

    fn set_loading(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, sink: &Sink) {
        self.clear(tree, input, env, sink);
        tree.set_alpha(self.loading, 1.0);
    }

    fn finish_loading_text(&mut self, tree: &mut Tree, text: &str) {
        tree.set_alpha(self.loading, 0.0);
        tree.set_text(self.content_text, text);
    }

    fn set_link(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, sink: &Sink, text: &str, action: LinkAction) {
        self.clear(tree, input, env, sink);
        tree.set_text(self.link_text, text);
        *self.action.borrow_mut() = Some(action);
    }

    fn set_date(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, sink: &Sink, date: Option<i64>) {
        match date {
            Some(ms) => {
                self.clear(tree, input, env, sink);
                tree.set_alpha(self.date, 1.0);
                tree.set_text(self.date, &humanize::humanize(ms, humanize::now_ms()));
            }
            None => self.set_text(tree, input, env, sink, "-"),
        }
    }

    fn set_tags(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, sink: &Sink, tags: &[String]) {
        self.clear(tree, input, env, sink);
        self.tags.set_tags(tree, input, env, sink, tags);
    }

    /// lazer: MetadataDisplay.Update (`contentLinkText.MaxWidth = ChildSize.X`)
    fn update(&mut self, tree: &mut Tree) {
        let w = tree.child_size(self.root).x;
        tree.set_max_width(self.link_text, w);
        self.tags.update(tree);
        let _ = (self.container, self.link);
    }
}

/// The Details tab's content.
pub struct MetadataWedge {
    pub root: NodeId,
    wrappers: Vec<NodeId>,
    creator: MetadataDisplay,
    source: MetadataDisplay,
    genre: MetadataDisplay,
    language: MetadataDisplay,
    submitted: MetadataDisplay,
    ranked: MetadataDisplay,
    user_tags: MetadataDisplay,
    mapper_tags: MetadataDisplay,
    sink: Sink,
    lookup_pending: bool,
}

impl MetadataWedge {
    /// lazer: BeatmapMetadataWedge.load (hidden: `StartHidden`).
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, env: &Env) -> MetadataWedge {
        let sink: Sink = Rc::default();
        let root = named(tree, parent, "BeatmapMetadataWedge");
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_auto_size_axes(root, Axes::Y);
        tree.set_padding(root, MarginPadding { top: 4.0, ..MarginPadding::default() });
        tree.set_width(root, 0.9);
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_relative_size_axes(flow, Axes::X);
        tree.set_auto_size_axes(flow, Axes::Y);
        tree.set_direction(flow, FillDirection::Vertical);
        tree.set_spacing(flow, v2(0.0, 4.0));
        tree.set_shear(flow, SHEAR);

        // metadata wedge
        let w1 = shear_aligning_wrapper(tree, flow, Axes::X);
        let c1 = tree.add(w1, Kind::Container);
        tree.set_corner_radius(c1, 10.0);
        tree.set_masking(c1, true);
        tree.set_relative_size_axes(c1, Axes::X);
        tree.set_auto_size_axes(c1, Axes::Y);
        let _bg = wedge_background(tree, c1, &env.provider, false);
        let pad = tree.add(c1, Kind::Container);
        tree.set_relative_size_axes(pad, Axes::X);
        tree.set_auto_size_axes(pad, Axes::Y);
        tree.set_shear(pad, v2(-SHEAR.x, 0.0));
        tree.set_padding(pad, MarginPadding { left: WEDGE_CONTENT_MARGIN, right: 35.0, top: 16.0, bottom: 16.0 });
        let main = tree.add(pad, Kind::FillFlow);
        tree.set_relative_size_axes(main, Axes::X);
        tree.set_auto_size_axes(main, Axes::Y);
        tree.set_direction(main, FillDirection::Vertical);
        tree.set_spacing(main, v2(0.0, 10.0));
        tree.set_auto_size_duration(main, (TRANSITION_DURATION / 3.0) as f32);
        tree.set_auto_size_easing(main, Easing::OutQuint);
        let grid = tree.add(main, Kind::Grid);
        tree.set_relative_size_axes(grid, Axes::X);
        tree.set_auto_size_axes(grid, Axes::Y);
        tree.set_grid_dimensions(grid, &[Dimension::AUTO_SIZE], &[Dimension::DISTRIBUTED, Dimension::DISTRIBUTED, Dimension::DISTRIBUTED]);
        let none: fn(&str) -> String = |s| s.to_string();
        let column = |tree: &mut Tree, input: &mut InputManager, i: usize, labels: [&str; 2]| {
            let f = tree.add_grid_cell(grid, 0, i, Kind::FillFlow);
            tree.set_relative_size_axes(f, Axes::X);
            tree.set_auto_size_axes(f, Axes::Y);
            tree.set_direction(f, FillDirection::Vertical);
            tree.set_spacing(f, v2(0.0, 10.0));
            [MetadataDisplay::new(tree, input, f, env, &sink, labels[0], none), MetadataDisplay::new(tree, input, f, env, &sink, labels[1], none)]
        };
        let [creator, genre] = column(tree, input, 0, ["Creator", "Genre"]);
        let [source, language] = column(tree, input, 1, ["Source", "Language"]);
        let [submitted, ranked] = column(tree, input, 2, ["Submitted", "Ranked"]);
        let user_tags = MetadataDisplay::new(tree, input, main, env, &sink, "User Tags", |t| format!("tag=\"{t}\"!"));
        tree.set_alpha(user_tags.root, 0.0);
        let mapper_tags = MetadataDisplay::new(tree, input, main, env, &sink, "Mapper Tags", none);

        // the online wedges: hidden shells
        let mut wrappers = vec![w1];
        for i in 0..2 {
            let w = shear_aligning_wrapper(tree, flow, Axes::X);
            let c = tree.add(w, Kind::Container);
            tree.set_alpha(c, 0.0);
            tree.set_corner_radius(c, 10.0);
            tree.set_masking(c, true);
            tree.set_relative_size_axes(c, Axes::X);
            // lazer laid the wedge out once before it hid (the ratings grid: 16 + 16 of padding, the fail/retry graph: 65 + 32); a hidden
            // composite is not laid out again. shortcut: that height is set, upgrade when the wedges get their content.
            tree.set_height(c, if i == 0 { 32.0 } else { 97.0 });
            // updateSubWedgeVisibility without an online beatmap: `FadeOut(300).MoveToX(-50, 300)` (done long before the first frame anyone sees)
            tree.set_x(c, -50.0);
            let _bg = wedge_background(tree, c, &env.provider, false);
            if i == 0 {
                // ratingsWedge: the grid of the three rating displays, empty here (it only gives the wedge its 16 + 16 of padding)
                let g = tree.add(c, Kind::Container);
                tree.set_type_name(g, "GridContainer");
                tree.set_relative_size_axes(g, Axes::X);
                tree.set_auto_size_axes(g, Axes::Y);
                tree.set_shear(g, v2(-SHEAR.x, 0.0));
                tree.set_padding(g, MarginPadding { left: WEDGE_CONTENT_MARGIN, right: 40.0, top: 16.0, bottom: 16.0 });
            } else {
                // failRetryWedge: `FailRetryDisplay` is 65 high (its graph); shortcut: an empty box of that height
                let inner = tree.add(c, Kind::Container);
                tree.set_relative_size_axes(inner, Axes::X);
                tree.set_auto_size_axes(inner, Axes::Y);
                tree.set_shear(inner, v2(-SHEAR.x, 0.0));
                tree.set_padding(inner, MarginPadding { left: WEDGE_CONTENT_MARGIN, right: 40.0, top: 16.0, bottom: 16.0 });
                let d = named(tree, inner, "FailRetryDisplay");
                tree.set_relative_size_axes(d, Axes::X);
                tree.set_height(d, 65.0);
            }
            wrappers.push(w);
        }

        // StartHidden: PopOut at load
        tree.set_alpha(root, 0.0);
        tree.set_x(root, -100.0);
        MetadataWedge {
            root,
            wrappers,
            creator,
            source,
            genre,
            language,
            submitted,
            ranked,
            user_tags,
            mapper_tags,
            sink,
            lookup_pending: false,
        }
    }

    /// `PopIn`
    pub fn show(&self, tree: &mut Tree) {
        tree.apply_op(self.root, Op::FadeIn { duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::MoveToX { x: 0.0, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
    }

    /// `Hide()` then `Expire()` (the area replaces the wedge): fades out and goes.
    pub fn hide_and_expire(&self, tree: &mut Tree) {
        tree.apply_op(self.root, Op::FadeOut { duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::MoveToX { x: -100.0, duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        tree.apply_op(self.root, Op::Expire { calculate_lifetime_start: false });
    }

    /// lazer: BeatmapMetadataWedge.updateDisplay and `updateOnlineDisplay` with a completed lookup that found nothing.
    pub fn set_data(&mut self, tree: &mut Tree, input: &mut InputManager, env: &Env, data: &MetadataData) {
        let sink = self.sink.clone();
        self.creator.set_link(tree, input, env, &sink, &data.creator, LinkAction::UserProfile(data.creator.clone()));
        if data.source.is_empty() {
            self.source.set_text(tree, input, env, &sink, "-");
        } else {
            self.source.set_link(tree, input, env, &sink, &data.source, LinkAction::Search(data.source.clone()));
        }
        if data.tags.is_empty() {
            self.mapper_tags.set_tags(tree, input, env, &sink, &[]);
        } else {
            let tags: Vec<String> = data.tags.split(' ').map(str::to_string).collect();
            self.mapper_tags.set_tags(tree, input, env, &sink, &tags);
        }
        self.submitted.set_date(tree, input, env, &sink, data.submitted_ms);
        self.ranked.set_date(tree, input, env, &sink, data.ranked_ms);
        // updateOnlineDisplay: `online_id < 0` completes synchronously with no result; otherwise show spinner until the offline lookup answers
        if data.online_id < 0 {
            self.lookup_pending = false;
            self.genre.set_text(tree, input, env, &sink, "-");
            self.language.set_text(tree, input, env, &sink, "-");
        } else {
            self.lookup_pending = true;
            self.genre.set_loading(tree, input, env, &sink);
            self.language.set_loading(tree, input, env, &sink);
        }
        // updateUserTags
        if data.user_tags.is_empty() {
            tree.apply_op(self.user_tags.root, Op::FadeOut { duration: TRANSITION_DURATION, easing: Easing::OutQuint });
        } else {
            tree.apply_op(self.user_tags.root, Op::FadeIn { duration: TRANSITION_DURATION, easing: Easing::OutQuint });
            self.user_tags.set_tags(tree, input, env, &sink, &data.user_tags);
        }
    }

    /// What the user clicked since the last call.
    pub fn take_events(&self) -> Vec<DetailsEvent> {
        std::mem::take(&mut *self.sink.borrow_mut())
    }

    pub fn update(&mut self, tree: &mut Tree) {
        if self.lookup_pending {
            self.lookup_pending = false;
            self.genre.finish_loading_text(tree, "-");
            self.language.finish_loading_text(tree, "-");
        }
        for w in self.wrappers.clone() {
            update_shear_aligning(tree, w);
        }
        for d in [&mut self.creator, &mut self.source, &mut self.genre, &mut self.language, &mut self.submitted, &mut self.ranked, &mut self.user_tags, &mut self.mapper_tags] {
            d.update(tree);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::theme::OverlayColourProvider;

    fn test_env() -> Env {
        Env {
            glyphs: Default::default(),
            circulars: Default::default(),
            hover_playback: Default::default(),
            provider: OverlayColourProvider::BLUE,
            mod_icons: Default::default(),
        }
    }

    fn text_of(tree: &Tree, id: NodeId) -> &str {
        tree.node(id).text.as_ref().map(|t| t.text.as_str()).unwrap_or("")
    }

    #[test]
    fn offline_lookup_shows_spinner_then_dash_for_online_id_and_dash_at_once_for_local() {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root = tree.root();
        let env = test_env();
        let mut wedge = MetadataWedge::build(&mut tree, &mut input, root, &env);

        // OnlineID >= 0: spinner is shown while lookup is in progress, then "-" once offline lookup completes on update
        wedge.set_data(&mut tree, &mut input, &env, &MetadataData { creator: "c".into(), online_id: 123, ..Default::default() });
        assert_eq!(tree.node(wedge.genre.loading).alpha, 1.0);
        assert_eq!(tree.node(wedge.language.loading).alpha, 1.0);
        assert_eq!(text_of(&tree, wedge.genre.content_text), "");

        wedge.update(&mut tree);
        assert_eq!(tree.node(wedge.genre.loading).alpha, 0.0);
        assert_eq!(tree.node(wedge.language.loading).alpha, 0.0);
        assert_eq!(text_of(&tree, wedge.genre.content_text), "-");
        assert_eq!(text_of(&tree, wedge.language.content_text), "-");

        // OnlineID < 0: completes synchronously with "-"
        wedge.set_data(&mut tree, &mut input, &env, &MetadataData { creator: "c".into(), online_id: -1, ..Default::default() });
        assert_eq!(tree.node(wedge.genre.loading).alpha, 0.0);
        assert_eq!(tree.node(wedge.language.loading).alpha, 0.0);
        assert_eq!(text_of(&tree, wedge.genre.content_text), "-");
        assert_eq!(text_of(&tree, wedge.language.content_text), "-");
    }
}
