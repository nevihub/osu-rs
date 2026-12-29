//! The carousel's drawables: `BeatmapCarousel` (scroll container, panels, scroll bar, loading layer) turning the model of `carousel.rs`
//! into panels each frame.
//!
//! lazer: osu.Game/Graphics/Carousel/Carousel.cs Carousel<T>.Update / updateDisplayedRange / expirePanel / GetPanelXOffset
//! lazer: osu.Game/Graphics/Carousel/Carousel.ScrollContainer.cs Carousel<T>.ScrollContainer (+ ScrollBar)
//! lazer: osu.Game/Screens/Select/BeatmapCarousel.cs BeatmapCarousel (GetDrawableForDisplay)
//! lazer: osu-framework Graphics/Containers/ScrollContainer.cs ScrollContainer.UpdateAfterChildren (scroll bar size and place)

use super::carousel::{Carousel, Model, SCROLLBAR_PADDING_BOTTOM, SCROLLBAR_PADDING_TOP};
use super::panel::*;
use super::panel_beatmap::BeatmapPanel;
use super::panel_background::BgKey;
use super::panel_group::GroupPanel;
use super::panel_set::SetPanel;
use super::panel_standalone::StandalonePanel;
use super::theme::OverlayColourProvider;
use super::ui::*;
use crate::hover::LastHoverPlayback;
use crate::scroll_drag::DragHandle;
use osu_ui::*;
use std::collections::HashMap;

/// lazer: Carousel.ScrollContainer: `SCROLL_BAR_WIDTH` of osu-framework's ScrollContainer
const SCROLL_BAR_WIDTH: f32 = 10.0;
const EXPANDED_SIZE_RATIO: f32 = 2.0;

enum Kinded {
    Set(SetPanel),
    Beatmap(BeatmapPanel),
    Standalone(StandalonePanel),
    Group(GroupPanel),
}

/// `DrawablePool<T>` of each panel class (lazer's `BeatmapCarousel` pools): panels that left the screen wait here, detached from the
/// tree with all their state, and come back through `attach` and `prepare` (`PrepareForUse`).
#[derive(Default)]
struct Pools {
    set: Vec<SetPanel>,
    beatmap: Vec<BeatmapPanel>,
    standalone: Vec<StandalonePanel>,
    group: Vec<GroupPanel>,
}

/// More panels than this that have left the screen are freed instead of kept (a pool's `maximumSize`).
const POOL_MAX: usize = 150;

struct Live {
    panel: Kinded,
    /// `DrawYPosition`
    draw_y: f64,
    /// `Item` (None while the panel fades away)
    item: Option<usize>,
    model: Model,
    expires_at: Option<f64>,
    id: u32,
}

impl Live {
    // lazer: PanelLocalRankDisplay.localScoresChanged, keyed by the exact difficulty revision.
    fn refresh_rank(&mut self, tree: &mut Tree, model: &Carousel) {
        let Model::Beatmap(s, d, _) = self.model else { return };
        let display = match &mut self.panel {
            Kinded::Beatmap(p) => &mut p.local_rank,
            Kinded::Standalone(p) => &mut p.local_rank,
            _ => return,
        };
        let hash = &model.sets[s as usize].difficulties[d as usize].md5;
        display.set_rank(tree, hash.as_ref().and_then(|m| m.with_str(|m| model.local_ranks().get(m).copied())));
    }

    fn core(&self) -> &PanelCore {
        match &self.panel {
            Kinded::Set(p) => &p.core,
            Kinded::Beatmap(p) => &p.core,
            Kinded::Standalone(p) => &p.core,
            Kinded::Group(p) => &p.core,
        }
    }
    fn core_mut(&mut self) -> &mut PanelCore {
        match &mut self.panel {
            Kinded::Set(p) => &mut p.core,
            Kinded::Beatmap(p) => &mut p.core,
            Kinded::Standalone(p) => &mut p.core,
            Kinded::Group(p) => &mut p.core,
        }
    }
}

pub struct CarouselView {
    pub root: NodeId,
    pub scroll: NodeId,
    /// the input side of the scroll container: what its node and its scrollbar queue
    pub drag: DragHandle,
    scroll_content: NodeId,
    panels: NodeId,
    scrollbar: NodeId,
    scrollbar_box: NodeId,
    pub loading_layer: NodeId,
    live: Vec<Live>,
    pub visually_focus_selected: bool,
    selection_focus_offset: f64,
    by_model: HashMap<Model, usize>,
    /// `by_model` is stale (live membership changed since it was built).
    index_dirty: bool,
    next_id: u32,
    pub events: PanelEvents,
    glyphs: Glyphs,
    circulars: Circulars,
    hover_playback: LastHoverPlayback,
    provider: OverlayColourProvider,
    last_layout: (f32, f32),
    scrollbar_valid: bool,
    /// `DifficultyRange`-style cache: the star ratings are what the panels get from the library
    pub star_delay_ms: f64,
    pools: Pools,
    /// scratch vectors, kept so a frame allocates nothing in steady state
    to_display: Vec<usize>,
    ordered: Vec<(f64, usize)>,
    visible: Vec<bool>,
    /// how many panels each class has made (the pools' `CurrentPoolSize`), for the tests
    pub made: [usize; 4],
    /// how many panels came back from a pool instead of being made, for the tests
    pub reused: usize,
    /// `PanelSetBackground.loadContentIfRequired` handed these loads out this frame (centre-out, by construction of the delay),
    /// until `take_panel_picture_requests`
    panel_picture_requests: Vec<BgKey>,
    /// `LocalisationParameters.PreferOriginalScript` (`FrameworkSetting.ShowUnicode`): the panels' `RomanisableString`s show it
    pub prefer_unicode: bool,
}

impl CarouselView {
    /// `new BeatmapCarousel` (`Carousel` ctor + `BeatmapCarousel.load`): the nodes in the order of the oracle's dump.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, glyphs: &Glyphs, circulars: &Circulars, hover_playback: &LastHoverPlayback, provider: OverlayColourProvider) -> CarouselView {
        let root = named(tree, parent, "BeatmapCarousel");
        tree.set_relative_size_axes(root, Axes::BOTH);

        // Carousel.ScrollContainer
        let scroll = named(tree, root, "ScrollContainer");
        tree.set_relative_size_axes(scroll, Axes::BOTH);
        let scroll_content = tree.add(scroll, Kind::Container);
        tree.set_relative_size_axes(scroll_content, Axes::X);
        tree.set_auto_size_axes(scroll_content, Axes::Y);
        let panels = tree.add(scroll_content, Kind::Container);
        tree.set_name(panels, "Layout content");
        tree.set_relative_size_axes(panels, Axes::X);

        // ScrollBar: Blending = Additive, Size = (20, 10), Margin = 3, TopRight, Colour = Gray8, Child = Circle (TopRight, Width = 1 / 2)
        let scrollbar = named(tree, scroll, "ScrollBar");
        tree.set_relative_size_axes(scrollbar, Axes::Y);
        tree.set_anchor(scrollbar, Anchor::TOP_RIGHT);
        tree.set_origin(scrollbar, Anchor::TOP_RIGHT);
        tree.set_blending(scrollbar, BlendingParameters::ADDITIVE);
        tree.set_size(scrollbar, v2(SCROLL_BAR_WIDTH * EXPANDED_SIZE_RATIO, SCROLL_BAR_WIDTH));
        tree.set_margin(scrollbar, MarginPadding { left: 3.0, right: 3.0, top: 0.0, bottom: 0.0 });
        let gray8 = ColourInfo::from_color4(hex_colour("888"));
        tree.set_colour(scrollbar, gray8);
        let sb = circle(tree, scrollbar, circulars);
        tree.set_relative_size_axes(sb, Axes::BOTH);
        tree.set_anchor(sb, Anchor::TOP_RIGHT);
        tree.set_origin(sb, Anchor::TOP_RIGHT);
        tree.set_width(sb, 1.0 / EXPANDED_SIZE_RATIO);
        tree.set_height(sb, 1.0);
        // Scrollbar.Hide() then FadeTo at the first update
        tree.set_alpha(scrollbar, 0.0);

        // BeatmapCarousel: the loading layer, then the panel pools
        let loading_layer = named(tree, root, "LoadingLayer");
        tree.set_relative_size_axes(loading_layer, Axes::BOTH);
        tree.set_anchor(loading_layer, Anchor::CENTRE);
        tree.set_origin(loading_layer, Anchor::CENTRE);
        tree.set_alpha(loading_layer, 0.0);
        let inner = tree.add(loading_layer, Kind::Container);
        tree.set_scale(inner, v2(0.6, 0.6));
        tree.set_anchor(inner, Anchor::CENTRE);
        tree.set_origin(inner, Anchor::CENTRE);
        tree.set_size(inner, v2(1.0, 1.0));
        tree.set_masking(inner, true);
        tree.set_corner_radius(inner, 20.0);
        let b = fill_box(tree, inner);
        tree.set_colour(b, ColourInfo::from_color4(Color4::BLACK));
        tree.set_alpha(b, 0.7);
        let tri = tree.add(inner, Kind::Triangles);
        tree.set_relative_size_axes(tri, Axes::BOTH);
        tree.set_anchor(tri, Anchor::CENTRE);
        tree.set_origin(tri, Anchor::CENTRE);
        tree.set_colour(tri, ColourInfo::from_color4(Color4::BLACK));
        tree.set_alpha(tri, 0.2);
        tree.set_triangles_rng(tri, Box::new(crate::rng::next_single));
        let spinner_icon = sprite_icon(tree, inner, None, 1.0);
        tree.set_relative_size_axes(spinner_icon, Axes::BOTH);
        tree.set_anchor(spinner_icon, Anchor::CENTRE);
        tree.set_scale(spinner_icon, v2(0.6, 0.6));
        let syncer = named(tree, loading_layer, "LoadingSpinnerBeatSyncer");
        let _ = syncer;
        // the panel pools (`DrawablePool<...>`): empty, they only exist in the tree
        for _ in 0..7 {
            let p = named(tree, root, "DrawablePool");
            let _ = p;
        }
        // Carousel.ScrollContainer: `ReceivePositionalInputAt => true` (the right-mouse scroll works outside of the list), and the
        // framework's `OnMouseDown`, `OnDragStart` and `OnScroll` of `ScrollContainer`
        tree.set_input(scroll, InputProps { handle_positional_input: true, receive_positional_everywhere: true, ..InputProps::DEFAULT });
        let drag = DragHandle::new(scroll_content, false);
        // `Panel : IHasContextMenu`
        drag.allow_absolute_scroll(&["PanelBeatmapSet", "PanelBeatmap", "PanelBeatmapStandalone", "PanelGroup"]);
        // Carousel.ScrollContainer.ScrollBar: the pointer events of ScrollbarContainer and `updateVisuals`
        tree.set_input(scrollbar, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        {
            let h = drag.clone();
            let drag_offset = std::cell::Cell::new(0.0f32);
            let capturing = std::cell::Cell::new(false);
            let highlight = provider.highlight1();
            let default_colour = hex_colour("888");
            input.set_handler(
                scrollbar,
                Box::new(move |tree, _ctx, e| {
                    let bar = e.target;
                    // updateVisuals(e): the box's colour, and its width (`IsHovered || IsDragged`)
                    let visuals = |tree: &mut Tree, hovered: bool, dragged: bool| {
                        let colour = if capturing.get() {
                            highlight
                        } else if hovered {
                            Color4::WHITE
                        } else {
                            default_colour
                        };
                        if let Some(b) = tree.node(bar).children.first().copied() {
                            tree.apply_op(b, Op::FadeColour { colour: ColourInfo::from_color4(colour), duration: 100.0, easing: Easing::None });
                            if hovered || dragged {
                                tree.apply_op(b, Op::ResizeWidthTo { width: 1.0, duration: 300.0, easing: Easing::OutElasticHalf });
                            } else {
                                tree.apply_op(b, Op::ResizeWidthTo { width: 1.0 / EXPANDED_SIZE_RATIO, duration: 200.0, easing: Easing::OutQuint });
                            }
                        }
                    };
                    match e.kind {
                        EventKind::Hover => {
                            visuals(tree, true, tree.node(bar).input.is_dragged);
                            true
                        }
                        EventKind::HoverLost => {
                            visuals(tree, false, tree.node(bar).input.is_dragged);
                            false
                        }
                        EventKind::MouseDown { button: MouseButton::Left, .. } => {
                            let handled = h.handle_scrollbar(tree, e, &drag_offset);
                            if handled {
                                capturing.set(true);
                                visuals(tree, tree.node(bar).input.is_hovered, tree.node(bar).input.is_dragged);
                            }
                            handled
                        }
                        EventKind::DragEnd { .. } => {
                            visuals(tree, tree.node(bar).input.is_hovered, false);
                            false
                        }
                        EventKind::MouseUp { button: MouseButton::Left, .. } => {
                            capturing.set(false);
                            visuals(tree, tree.node(bar).input.is_hovered, tree.node(bar).input.is_dragged);
                            false
                        }
                        _ => h.handle_scrollbar(tree, e, &drag_offset),
                    }
                }),
            );
        }
        CarouselView {
            root,
            scroll,
            drag,
            scroll_content,
            panels,
            scrollbar,
            scrollbar_box: sb,
            loading_layer,
            live: Vec::new(),
            visually_focus_selected: false,
            selection_focus_offset: 0.0,
            by_model: HashMap::new(),
            index_dirty: false,
            next_id: 0,
            events: PanelEvents::default(),
            glyphs: glyphs.clone(),
            circulars: circulars.clone(),
            hover_playback: hover_playback.clone(),
            provider,
            last_layout: (-1.0, -1.0),
            scrollbar_valid: false,
            star_delay_ms: 0.0,
            prefer_unicode: false,
            pools: Pools::default(),
            to_display: Vec::new(),
            ordered: Vec::new(),
            visible: Vec::new(),
            made: [0; 4],
            reused: 0,
            panel_picture_requests: Vec::new(),
            // lazer: LocalisationParameters.DEFAULT prefers the romanised side
                    }
    }

    /// `LocalisationParameters.PreferOriginalScript` changed (`FrameworkSetting.ShowUnicode`): the live set and standalone panels show the other side of their
    /// `RomanisableString`s. Only the panels on show are touched (no refilter, no scroll or selection change); pooled panels take the flag at their next `prepare`.
    pub fn set_prefer_unicode(&mut self, tree: &mut Tree, model: &Carousel, prefer: bool) {
        if self.prefer_unicode == prefer {
            return;
        }
        self.prefer_unicode = prefer;
        for l in &mut self.live {
            if l.item.is_none() {
                continue;
            }
            match (&mut l.panel, l.model) {
                (Kinded::Set(p), Model::Set(s, _)) => p.set_texts(tree, &model.sets[s as usize], prefer),
                (Kinded::Standalone(p), Model::Beatmap(s, _, _)) => p.set_texts(tree, &model.sets[s as usize], prefer),
                _ => {}
            }
        }
    }

    /// The panels currently in the tree.
    pub fn panel_count(&self) -> usize {
        self.live.len()
    }

    /// The panel background loads `PanelSetBackground.loadContentIfRequired` handed out since the last call, nearest the
    /// carousel's centre first (a panel's delay grows with its distance, so the order is centre-out by construction).
    pub fn take_panel_picture_requests(&mut self) -> Vec<BgKey> {
        std::mem::take(&mut self.panel_picture_requests)
    }

    /// A finished picture reaches its panel (`LoadComponentAsync`'s callback): the sprite fades in over 400 ms when the panel
    /// is over the carousel (`beatmapCarousel.ScreenSpaceDrawQuad.Intersects(sprite.ScreenSpaceDrawQuad)`), at once otherwise.
    /// Only panels that asked for this picture take it (`PanelBackground.awaiting_picture`): two standalone panels of one set
    /// share a file but each panel's own load starts at its own centre-out delay, so they fade in at different times.
    /// Returns whether a live panel took it.
    pub fn set_panel_picture(&mut self, tree: &mut Tree, key: &BgKey, texture: Texture) -> bool {
        let carousel_q = tree.screen_space_draw_quad(self.scroll);
        // every live panel with this key: difficulties of one set shown as standalone rows share a picture file
        let mut taken = false;
        for l in &mut self.live {
            if l.item.is_none() {
                continue;
            }
            let panel = match &mut l.panel {
                Kinded::Set(p) if p.background.awaiting_picture(key) => Some(p.core.root),
                Kinded::Standalone(p) if p.background.awaiting_picture(key) => Some(p.core.root),
                _ => None,
            };
            if let Some(root) = panel {
                let q = tree.screen_space_draw_quad(root);
                let on_screen = q.tl.x < carousel_q.br.x && q.br.x > carousel_q.tl.x && q.tl.y < carousel_q.br.y && q.br.y > carousel_q.tl.y;
                match &mut l.panel {
                    Kinded::Set(p) => p.set_picture(tree, texture.clone(), on_screen),
                    Kinded::Standalone(p) => p.set_picture(tree, texture.clone(), on_screen),
                    _ => unreachable!(),
                }
                taken = true;
            }
        }
        taken
}

    /// The picture key the live panel for `model` shows (for the tests).
    pub fn panel_background_key(&self, model: Model) -> Option<BgKey> {
        let l = self.live.iter().find(|l| l.model == model && l.item.is_some())?;
        match &l.panel {
            Kinded::Set(p) => p.background.key().cloned(),
            Kinded::Standalone(p) => p.background.key().cloned(),
            _ => None,
        }
    }

    /// Releases every live and pooled panel's background sprite so their GPU strip textures leave memory during play.
    pub fn release_panel_pictures(&mut self, tree: &mut Tree) {
        for live in &mut self.live {
            match &mut live.panel {
                Kinded::Set(p) => p.background.release_picture(tree),
                Kinded::Standalone(p) => p.background.release_picture(tree),
                Kinded::Beatmap(_) | Kinded::Group(_) => {}
            }
        }
        self.clear_pools(tree);
    }

    /// Disposes all detached pooled panels so their UI subtrees leave memory during play; live panels stay intact.
    pub fn clear_pools(&mut self, tree: &mut Tree) {
        for p in self.pools.set.drain(..) { self.circulars.forget_subtree(tree, p.core.root); tree.dispose(p.core.root); }
        for p in self.pools.beatmap.drain(..) { self.circulars.forget_subtree(tree, p.core.root); tree.dispose(p.core.root); }
        for p in self.pools.standalone.drain(..) { self.circulars.forget_subtree(tree, p.core.root); tree.dispose(p.core.root); }
        for p in self.pools.group.drain(..) { self.circulars.forget_subtree(tree, p.core.root); tree.dispose(p.core.root); }
    }

    /// `Carousel.Activate(item)` was called for `item`: the panel (when it has one) flashes (`Panel.Activated`).
    pub fn activated(&mut self, tree: &mut Tree, model: Model) {
        self.rebuild_index();
        if let Some(&i) = self.by_model.get(&model) {
            self.live[i].core_mut().activated(tree);
        }
    }

    /// A beat of the beat sync source reaches every panel's `PulsatingBox` (`BeatSyncedContainer.Update` -> `OnNewBeat`).
    pub fn on_new_beat(&mut self, tree: &mut Tree, beat_index: i32, beat_length: f64, beats_per_bar: i32) {
        for l in &self.live {
            // `BeatSyncedContainer.Update` runs only where `UpdateSubTree` reaches (not under a composite that is masked away)
            if !tree.is_updated(l.core().selection_layer.node) {
                continue;
            }
            l.core().selection_layer.on_new_beat(tree, beat_index, beat_length, beats_per_bar);
        }
    }

    /// The clicks the panels collected since the last call.
    pub fn take_clicks(&mut self) -> Vec<Model> {
        let mut rest = Vec::new();
        let mut out = Vec::new();
        for e in std::mem::take(&mut *self.events.borrow_mut()) {
            match e {
                PanelEvent::Clicked(id) => {
                    if let Some(l) = self.live.iter().find(|l| l.id == id)
                        && l.item.is_some()
                    {
                        out.push(l.model);
                    }
                }
                other => rest.push(other),
            }
        }
        *self.events.borrow_mut() = rest;
        out
    }

    /// The right-clicks on panels since the last call: `(model, pointer in screen space)` per panel (`Panel.ContextMenuItems`).
    pub fn take_context_menus(&mut self) -> Vec<(Model, Vec2)> {
        let mut rest = Vec::new();
        let mut out = Vec::new();
        for e in std::mem::take(&mut *self.events.borrow_mut()) {
            match e {
                PanelEvent::ContextMenu(id, at) => {
                    if let Some(l) = self.live.iter().find(|l| l.id == id)
                        && l.item.is_some()
                    {
                        out.push((l.model, at));
                    }
                }
                other => rest.push(other),
            }
        }
        *self.events.borrow_mut() = rest;
        out
    }

    /// One frame (`Carousel.Update`, then the scroll container's `UpdateAfterChildren`): display range, panels, scroll bar.
    pub fn update(&mut self, tree: &mut Tree, input: &mut InputManager, model: &mut Carousel, dt: f64, now: f64) {
        // the model: selection refresh, scroll operations, the exponential scroll
        let draw_h = tree.draw_size(self.scroll).y;
        if draw_h <= 0.0 {
            // not laid out yet
            return;
        }
        model.scroll.scrollbar_size = tree.draw_size(self.scrollbar).y;
        model.set_geometry(draw_h, model.bleed_top, model.bleed_bottom);
        model.update(dt);
        tree.set_height(self.panels, model.scroll.content);

        if let Some(range) = model.take_display_range() {
            self.update_displayed_range(tree, input, model, range, now);
        }
        self.drop_expired(tree, now);
        self.rebuild_index();

        // `PanelSetBackground.loadContentIfRequired` measures the panel against the carousel's draw quad
        let carousel_q = tree.screen_space_draw_quad(self.scroll);
        let carousel_centre_y = (carousel_q.tl.y + carousel_q.br.y) / 2.0;
        let carousel_height = carousel_q.br.y - carousel_q.tl.y;
        let selected_y = model.current_selection_item().map(|i| model.items[i].y).unwrap_or(0.0);
        let sel_item = model.current_selection_item();
        let key_item = model.keyboard_selection_item();
        let bleed_top = model.bleed_top;
        // visibleHalfHeight
        let half = (draw_h + model.bleed_bottom + model.bleed_top) / 2.0;
        let current = model.scroll.current;
        // lazer: BeatmapCarousel.cs BeatmapCarousel.Update / GetPanelXOffset
        let focus_target = if self.visually_focus_selected { 300.0 } else { 0.0 };
        self.selection_focus_offset = damp_continuously(self.selection_focus_offset, focus_target, 100.0, dt);
        // The scroll container's inverse, hoisted out of the panel loop: only its Y output is
        // needed per panel, and with an identity linear part (no rotation/scale/shear) that is
        // `centre.y + inverse.r[2][1]` exactly, no matrix walk per panel.
        let scroll_inv = tree.draw_info(self.scroll).inverse;
        let scroll_identity = scroll_inv.r[0][0] == 1.0 && scroll_inv.r[0][1] == 0.0 && scroll_inv.r[1][0] == 0.0 && scroll_inv.r[1][1] == 1.0;
        // `DampContinuously(..., 50, dt)`'s factor is the same for every panel this frame: hoisted out of the loop (the same
        // `1 - 0.5.powf(dt / 50)` value `damp_continuously` computes per panel, then the same lerp).
        let damp50 = 1.0 - 0.5f64.powf(dt / 50.0);

        for i in 0..self.live.len() {
            let Some(item_index) = self.live[i].item else { continue };
            let item = &model.items[item_index];
            let depth = item.depth_layer as f32 + ((selected_y - item.y).abs() / draw_h as f64) as f32;
            let node = self.live[i].core().root;
            tree.change_child_depth(node, depth);
            if self.live[i].draw_y != item.y {
                // Interpolation.DampContinuously(c.DrawYPosition, c.Item.CarouselYPosition, 50, Time.Elapsed)
                let cur = self.live[i].draw_y;
                self.live[i].draw_y = cur + (item.y - cur) * damp50;
            }
            // panel.X = GetPanelXOffset(panel). Only the centre's Y (in scroll space) is used:
            // for a plain panel quad that is the TL/BR corner Ys' mean through the cached
            // DrawInfo — the same two transforms `screen_space_draw_quad` averages, bit for bit —
            // instead of building the whole quad and walking to the scroll container per panel.
            let pn = tree.node(node);
            let plain_quad = pn.buffered.as_deref().is_none_or(|b| !b.glow) && pn.sprite.as_deref().is_none_or(|s| s.edge_smoothness == Vec2::ZERO);
            let (centre, centre_y) = if plain_quad {
                let di = tree.draw_info(node);
                let ds = tree.draw_size(node);
                let tl = di.matrix.transform(Vec2::ZERO);
                let br = di.matrix.transform(v2(ds.x, ds.y));
                let c = v2((tl.x + br.x) / 2.0, (tl.y + br.y) / 2.0);
                (c, c.y)
            } else {
                let q = tree.screen_space_draw_quad(node);
                let c = v2((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
                (c, c.y)
            };
            let pos_y = if plain_quad && scroll_identity {
                centre_y + scroll_inv.r[2][1]
            } else if plain_quad {
                scroll_inv.transform(centre).y
            } else {
                tree.to_local_space(self.scroll, centre).y
            };
            let dist = (1.0f32 - (pos_y + bleed_top) / half).abs();
            let selected = sel_item == Some(item_index);
            let focus_x = if selected { 0.0 } else { self.selection_focus_offset as f32 };
            let x = offset_x(dist, half) + focus_x;
            let y = (self.live[i].draw_y - current) as f32;
            tree.set_position(node, v2(x, y));
            // lazer: Panel.ReceivePositionalInputAt (TopLevelContent's rectangle, grown by the carousel's input lenience above and below)
            let top_level = self.live[i].core().top_level;
            tree.set_hit_test(node, HitTest::Inflated { target: Some(top_level), margin: MarginPadding { top: item.lenience_above, bottom: item.lenience_below, ..MarginPadding::default() } });
            let keyboard = key_item == Some(item_index);
            let expanded = item.expanded;
            let live = &mut self.live[i];
            // `PanelSetBackground.Update`: accumulate the unpool time and hand the load out when the delay elapses
            let bg_request = match &mut live.panel {
                Kinded::Set(p) => p.update_background(tree, now, dt, carousel_centre_y, carousel_height, centre_y),
                Kinded::Standalone(p) => p.update_background(tree, now, dt, carousel_centre_y, carousel_height, centre_y),
                _ => None,
            };
            if let Some(key) = bg_request {
                self.panel_picture_requests.push(key);
            }
            match &mut live.panel {
                Kinded::Set(p) => {
                    p.core.set_selected(tree, now, selected);
                    p.core.set_keyboard_selected(tree, keyboard);
                    p.set_expanded(tree, now, expanded);
                    p.update(tree, now);
                }
                Kinded::Beatmap(p) => {
                    p.core.set_selected(tree, now, selected);
                    p.core.set_keyboard_selected(tree, keyboard);
                    p.core.set_expanded(tree, now, expanded);
                    p.update(tree, now);
                }
                Kinded::Standalone(p) => {
                    p.set_selected(tree, now, selected);
                    p.core.set_keyboard_selected(tree, keyboard);
                    p.core.set_expanded(tree, now, expanded);
                    p.update(tree, now);
                }
                Kinded::Group(p) => {
                    p.core.set_selected(tree, now, selected);
                    p.core.set_keyboard_selected(tree, keyboard);
                    p.set_expanded(tree, now, expanded);
                    p.set_count(tree, item.nested);
                    p.update(tree, now);
                }
            }
        }
        // the panels that are fading away still update (their transforms run in the tree); nothing else to do for them
        for l in self.live.iter_mut() {
            if l.item.is_none() {
                match &mut l.panel {
                    Kinded::Set(p) => p.update(tree, now),
                    Kinded::Beatmap(p) => p.update(tree, now),
                    Kinded::Standalone(p) => p.update(tree, now),
                    Kinded::Group(p) => p.update(tree, now),
                }
            }
        }
        self.update_scrollbar(tree, model, now);
    }

    /// The scroll container's `UpdateAfterChildren`: the bar's size (when the content or the viewport changed) and its place.
    fn update_scrollbar(&mut self, tree: &mut Tree, model: &Carousel, _now: f64) {
        let displayable = tree.child_size(self.scroll).y;
        let available = tree.draw_size(self.scroll_content).y;
        if (displayable, available) != self.last_layout {
            self.last_layout = (displayable, available);
            self.scrollbar_valid = false;
        }
        let size = tree.draw_size(self.scroll).y;
        if !self.scrollbar_valid {
            if size > 0.0 {
                // MinimumDimSize = SCROLL_BAR_WIDTH * 3
                let min = (SCROLL_BAR_WIDTH * 3.0 / size).min(1.0);
                let v = (if available > 0.0 { displayable / available } else { 0.0 }).clamp(min, 1.0);
                tree.apply_op(self.scrollbar, Op::ResizeTo { size: v2(SCROLL_BAR_WIDTH * EXPANDED_SIZE_RATIO, v), duration: 200.0, easing: Easing::OutQuint });
            }
            // ScrollbarVisible && Precision.DefinitelyBigger(AvailableContent, DisplayableContent, 1f) ? 1 : 0
            let visible = available > displayable + 1.0;
            tree.apply_op(self.scrollbar, Op::FadeTo { alpha: if visible { 1.0 } else { 0.0 }, duration: 200.0, easing: Easing::None });
            self.scrollbar_valid = true;
        }
        // ToScrollbarPosition(Current)
        let extent = model.scroll.extent();
        let y = if extent.abs() < 1e-3 {
            0.0
        } else {
            let bar_h = tree.draw_size(self.scrollbar).y as f64;
            let movement = (displayable as f64 - bar_h).max(0.0);
            (SCROLLBAR_PADDING_TOP + (movement - (SCROLLBAR_PADDING_TOP + SCROLLBAR_PADDING_BOTTOM)) * (model.scroll.current / extent)) as f32
        };
        tree.set_y(self.scrollbar, y);
    }

    /// `Carousel.GetDrawableForDisplay` + `DrawablePool.Get` + `PrepareForUse`: a panel from its class's pool (or a new one) for the item.
    fn make_panel(&mut self, tree: &mut Tree, input: &mut InputManager, model: &Carousel, item_index: usize, now: f64) -> Live {
        let item = &model.items[item_index];
        let env = PanelEnv { provider: self.provider, glyphs: &self.glyphs, circulars: &self.circulars, events: &self.events, hover_playback: &self.hover_playback };
        let panel = match item.model {
            Model::Group(g) => {
                let mut p = match self.pools.group.pop() {
                    Some(p) => {
                        tree.attach(self.panels, p.core.root);
                        self.reused += 1;
                        p
                    }
                    None => {
                        let id = self.next_id;
                        self.next_id += 1;
                        self.made[2] += 1;
                        GroupPanel::new(tree, input, &env, self.panels, id, now)
                    }
                };
                p.prepare(tree, now, item.depth_layer, model.group_def(g), item.nested);
                Kinded::Group(p)
            }
            Model::Set(s, g) => {
                let set = &model.sets[s as usize];
                let mut p = match self.pools.set.pop() {
                    Some(p) => {
                        tree.attach(self.panels, p.core.root);
                        self.reused += 1;
                        p
                    }
                    None => {
                        let id = self.next_id;
                        self.next_id += 1;
                        self.made[0] += 1;
                        SetPanel::new(tree, input, &env, self.panels, id, now)
                    }
                };
                model.visible_difficulties_into(s, g, &mut self.visible);
                p.prepare(tree, now, item.depth_layer, set, model.stars_of(s), &self.visible, s, self.prefer_unicode);
                Kinded::Set(p)
            }
            // `GetDrawableForDisplay`: `if (!grouping.BeatmapSetsGroupedTogether) return standalonePanelPool.Get();`
            Model::Beatmap(s, d, _) if !model.beatmaps_grouped_together() => {
                let set = &model.sets[s as usize];
                let mut p = match self.pools.standalone.pop() {
                    Some(p) => {
                        tree.attach(self.panels, p.core.root);
                        self.reused += 1;
                        p
                    }
                    None => {
                        let id = self.next_id;
                        self.next_id += 1;
                        self.made[3] += 1;
                        StandalonePanel::new(tree, input, &env, self.panels, id, now)
                    }
                };
                p.prepare(tree, now, item.depth_layer, set, d as usize, model.shown_stars(s, d), model.stars_of(s), s, self.prefer_unicode);
                Kinded::Standalone(p)
            }
            Model::Beatmap(s, d, _) => {
                let set = &model.sets[s as usize];
                let mut p = match self.pools.beatmap.pop() {
                    Some(p) => {
                        tree.attach(self.panels, p.core.root);
                        self.reused += 1;
                        p
                    }
                    None => {
                        let id = self.next_id;
                        self.next_id += 1;
                        self.made[1] += 1;
                        BeatmapPanel::new(tree, input, &env, self.panels, id, now)
                    }
                };
                p.prepare(tree, now, item.depth_layer, set, &set.difficulties[d as usize], model.shown_stars(s, d));
                Kinded::Beatmap(p)
            }
        };
        let id = match &panel {
            Kinded::Set(p) => p.core.id,
            Kinded::Beatmap(p) => p.core.id,
            Kinded::Standalone(p) => p.core.id,
            Kinded::Group(p) => p.core.id,
        };
        let mut live = Live { panel, draw_y: item.y, item: Some(item_index), model: item.model, expires_at: None, id };
        live.refresh_rank(tree, model);
        live
    }

    /// `Carousel.updateDisplayedRange`
    fn update_displayed_range(&mut self, tree: &mut Tree, input: &mut InputManager, model: &Carousel, range: Option<(usize, usize)>, now: f64) {
        let mut to_display = std::mem::take(&mut self.to_display);
        to_display.clear();
        if let Some((a, b)) = range {
            to_display.extend(model.visible_in_range(a, b).iter().map(|&i| i as usize));
        }
        // existing panels stay when their model is still to be displayed
        for i in 0..self.live.len() {
            if self.live[i].item.is_none() {
                continue;
            }
            let old_model = self.live[i].model;
            if let Some(pos) = to_display.iter().position(|&t| model.items[t].model == old_model) {
                self.live[i].item = Some(to_display[pos]);
                to_display.remove(pos);
                continue;
            }
            self.expire_panel(tree, i, now);
        }
        // new items get a panel
        let first_new = self.live.len();
        for &item_index in &to_display {
            let live = self.make_panel(tree, input, model, item_index, now);
            self.live.push(live);
            self.index_dirty = true;
        }
        self.rebuild_index();
        if !to_display.is_empty() {
            // newly added items spawn from just beneath the current interpolated position of the previous panel
            let scroll_q = tree.screen_space_draw_quad(self.scroll);
            let mut ordered = std::mem::take(&mut self.ordered);
            ordered.clear();
            for (i, l) in self.live.iter().enumerate() {
                let Some(item) = l.item else { continue };
                if i < first_new || to_display.contains(&item) {
                    let q = tree.screen_space_draw_quad(l.core().root);
                    if q.tl.y < scroll_q.bl.y && q.bl.y > scroll_q.tl.y {
                        ordered.push((model.items[item].y, i));
                    }
                }
            }
            ordered.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
            let n = ordered.len();
            for k in 0..n {
                let i = ordered[k].1;
                if let Some(item) = self.live[i].item
                    && to_display.contains(&item)
                    && k > 0
                    && k < n - 1
                {
                    self.live[i].draw_y = self.live[ordered[k - 1].1].draw_y;
                }
            }
            self.ordered = ordered;
        }
        self.to_display = to_display;
    }

    fn rebuild_index(&mut self) {
        if !self.index_dirty {
            return;
        }
        self.index_dirty = false;
        self.by_model.clear();
        for (i, l) in self.live.iter().enumerate() {
            if l.item.is_some() {
                self.by_model.insert(l.model, i);
            }
        }
    }

    /// `Carousel.expirePanel`
    fn expire_panel(&mut self, tree: &mut Tree, i: usize, now: f64) {
        let node = self.live[i].core().root;
        // expired panels should have a depth behind all other panels
        let d = tree.node(node).depth;
        tree.change_child_depth(node, d + 1024.0);
        tree.apply_op(node, Op::FadeOut { duration: 150.0, easing: Easing::OutQuint });
        let x = tree.node(node).position.x;
        tree.apply_op(node, Op::MoveToX { x: x + 100.0, duration: 200.0, easing: Easing::Out });
        self.live[i].expires_at = Some(now + 200.0);
        self.live[i].item = None;
        self.index_dirty = true;
        // `Item = null`, `Selected.Value = false`, `Expanded.Value = false`, `KeyboardSelected.Value = false`
        match &mut self.live[i].panel {
            Kinded::Set(p) => {
                p.core.set_selected(tree, now, false);
                p.core.set_keyboard_selected(tree, false);
                p.set_expanded(tree, now, false);
            }
            Kinded::Beatmap(p) => {
                p.core.set_selected(tree, now, false);
                p.core.set_keyboard_selected(tree, false);
                p.core.set_expanded(tree, now, false);
            }
            Kinded::Standalone(p) => {
                p.set_selected(tree, now, false);
                p.core.set_keyboard_selected(tree, false);
                p.core.set_expanded(tree, now, false);
            }
            Kinded::Group(p) => {
                p.core.set_selected(tree, now, false);
                p.core.set_keyboard_selected(tree, false);
                p.set_expanded(tree, now, false);
            }
        }
    }

    /// `Carousel.FilterAsync(clearExistingPanels: true)` once the filter is done (`filterReusesPanels` invalid): every panel on show expires and
    /// the items get new panels (`BeatmapCarousel.Filter`: the carousel switched between sets grouped together and standalone beatmaps).
    pub fn expire_panels(&mut self, tree: &mut Tree, now: f64) {
        for i in 0..self.live.len() {
            if self.live[i].item.is_some() {
                self.expire_panel(tree, i, now);
            }
        }
        self.rebuild_index();
    }

    /// A panel leaves the tree and waits in its pool (`FreeAfterUse`), or is freed when the pool is full.
    fn free_panel(&mut self, tree: &mut Tree, live: Live) {
        let node = live.core().root;
        tree.detach(node);
        // Panel.ReceivePositionalInputAt with no item: TopLevelContent alone
        tree.set_hit_test(node, HitTest::Delegate(live.core().top_level));
        let mut live = live;
        live.core_mut().free_after_use(tree);
        // `PanelBeatmapStandalone.FreeAfterUse`: `beatmapBackground.Beatmap = null`;
        // `PanelBeatmapSet.FreeAfterUse`: the scheduled retrieval is cancelled and the beatmap nulled too
        // (our set panel keeps a landed sprite, but re-asks when it has none — `PanelBackground::return_to_pool`)
        match &mut live.panel {
            Kinded::Standalone(p) => p.background.free_after_use(tree),
            Kinded::Set(p) => p.background.return_to_pool(),
            _ => {}
        }
        match live.panel {
            Kinded::Set(p) if self.pools.set.len() < POOL_MAX => self.pools.set.push(p),
            Kinded::Beatmap(p) if self.pools.beatmap.len() < POOL_MAX => self.pools.beatmap.push(p),
            Kinded::Standalone(p) if self.pools.standalone.len() < POOL_MAX => self.pools.standalone.push(p),
            Kinded::Group(p) if self.pools.group.len() < POOL_MAX => self.pools.group.push(p),
            _ => {
                self.circulars.forget_subtree(tree, node);
                tree.dispose(node);
            }
        }
    }

    /// Panels whose expiry transforms finished leave the tree (`Expire()` removes a dead child; a pooled panel is freed).
    fn drop_expired(&mut self, tree: &mut Tree, now: f64) {
        let mut i = 0;
        while i < self.live.len() {
            if self.live[i].item.is_none() && self.live[i].expires_at.is_some_and(|t| now >= t) {
                let live = self.live.swap_remove(i);
                self.index_dirty = true;
                self.free_panel(tree, live);
            } else {
                i += 1;
            }
        }
    }

    /// Every panel leaves the tree (the model is replaced).
    pub fn clear_panels(&mut self, tree: &mut Tree) {
        while let Some(l) = self.live.pop() {
            self.free_panel(tree, l);
        }
        self.by_model.clear();
        self.index_dirty = false;
    }

    /// New star ratings reached the model: the panels on show show them.
    pub fn refresh_stars(&mut self, tree: &mut Tree, model: &Carousel, now: f64) {
        for l in &mut self.live {
            match (&mut l.panel, l.model) {
                (Kinded::Beatmap(p), Model::Beatmap(s, d, _)) => p.set_stars(tree, now, model.shown_stars(s, d)),
                (Kinded::Standalone(p), Model::Beatmap(s, d, _)) => p.set_stars(tree, now, model.shown_stars(s, d)),
                (Kinded::Set(p), Model::Set(s, g)) => {
                    model.visible_difficulties_into(s, g, &mut self.visible);
                    p.set_spread(tree, &model.sets[s as usize], model.stars_of(s), &self.visible);
                }
                _ => {}
            }
        }
    }

    /// The difficulties whose beatmap panels are on show (`Item.IsVisible` panels: what `PanelBeatmap.computeStarRating` asks the cache for).
    pub fn live_beatmaps(&self) -> Vec<(u32, u16)> {
        self.live.iter().filter(|l| l.item.is_some()).filter_map(|l| if let Model::Beatmap(s, d, _) = l.model { Some((s, d)) } else { None }).collect()
    }

    /// A filter pass finished: the set panels on show show which of their difficulties match (`HandleFilterCompleted`
    /// `updateVisibleBeatmaps`).
    pub fn refresh_visible(&mut self, tree: &mut Tree, model: &Carousel) {
        for l in &mut self.live {
            if let (Kinded::Set(p), Model::Set(s, g), Some(_)) = (&mut l.panel, l.model, l.item) {
                model.visible_difficulties_into(s, g, &mut self.visible);
                p.set_spread(tree, &model.sets[s as usize], model.stars_of(s), &self.visible);
            } else if l.item.is_some() {
                l.refresh_rank(tree, model);
            }
        }
    }

    pub fn scrollbar_box(&self) -> NodeId {
        self.scrollbar_box
    }
}

/// `Interpolation.DampContinuously(current, target, halfTime, elapsedTime)`
pub fn damp_continuously(current: f64, target: f64, half_time: f64, elapsed: f64) -> f64 {
    let exponent = elapsed / half_time;
    // Damp(start, final, base, exponent): Lerp(start, final, 1 - Math.Pow(base, exponent))
    let t = 1.0 - 0.5f64.powf(exponent);
    current + (target - current) * t
}

/// lazer: Carousel.offsetX: the carousel appears round
pub fn offset_x(dist: f32, half_height: f32) -> f32 {
    // The radius of the circle the carousel moves on.
    const CIRCLE_RADIUS: f32 = 3.0;
    let discriminant = (CIRCLE_RADIUS * CIRCLE_RADIUS - dist * dist).max(0.0);
    (CIRCLE_RADIUS - discriminant.sqrt()) * half_height
}
