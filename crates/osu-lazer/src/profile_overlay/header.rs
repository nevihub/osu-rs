//! The profile header's widgets and filling the overlay with data, split out of `profile_overlay.rs` (size limit).
//!
//! lazer: osu.Game/Overlays/Profile/ProfileHeader.cs, Header/*.cs (TopHeaderContainer, DetailHeaderContainer,
//! CentreHeaderContainer, BottomHeaderContainer), Header/Components/*.cs (ProfileValueDisplay, ScoreRankInfo,
//! ProfileHeaderStatisticsButton, MessageUserButton, ToggleCoverButton), osu.Game/Overlays/UserProfileOverlay.cs

use super::*;

impl ProfileOverlay {
    // ---- data ----

    /// Feeds the overlay (`None` while the pp pass has not landed: lazers loading layer shows, the header empties).
    /// Rebuilds the rows at the initial page (5); "show more" then adds lazers 50.
    pub fn set_data(&mut self, tree: &mut Tree, input: &mut InputManager, data: Option<ProfileData>) {
        self.clear_ticks(tree);
        for n in self.best_rows.drain(..) {
            self.fixups.forget_subtree(tree, n);
            tree.remove(n);
        }
        for n in self.recent_rows.drain(..) {
            self.fixups.forget_subtree(tree, n);
            tree.remove(n);
        }
        self.best_visible = 0;
        self.recent_visible = 0;
        // stored first: rebuild_rows reads the lists back out of it
        self.data = data;
        if self.data.is_none() {
            // lazer with no user: the header's texts empty (and ExtendedDetails hides), the loading layer shows
            tree.set_text(self.username, "");
            tree.set_text(self.global_rank_value, "-");
            tree.set_text(self.country_rank_value, "-");
            tree.set_text(self.medal_value, "0");
            tree.set_text(self.pp_value, "0");
            tree.set_text(self.play_time_value, "0h 0m");
            for &g in &self.grade_counts {
                tree.set_text(g, "0");
            }
            for &v in &self.ext_values {
                tree.set_text(v, "");
            }
            tree.set_alpha(self.ext_panel, 0.0);
            tree.set_text(self.followers_value, "0");
            tree.set_text(self.mapping_value, "0");
            tree.set_text(self.level_text, "0");
            tree.set_text(self.level_progress_text, "0%");
            tree.set_width(self.level_progress_fill, 0.0);
            tree.set_text(self.join_date_text, "");
            self.message_content_alpha(tree, None);
            self.reset_header_loads(tree);
            tree.set_text(self.best_counter, "");
            tree.set_text(self.recent_counter, "");
            self.rank_graph.set_values(tree, Vec::new(), Vec::new());
            self.history_graph.set_values(tree, Vec::new(), Vec::new());
            tree.set_alpha(self.best_more, 0.0);
            tree.set_alpha(self.recent_more, 0.0);
            tree.apply_op(self.loading, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
        } else {
            let d = self.data.as_ref().expect("checked above");
            let rank_text = |r: Option<u64>| r.map(|v| format!("#{}", thousands(v as i64))).unwrap_or_else(|| "-".to_string());
            tree.set_text(self.username, &d.name.clone());
            tree.set_text(self.global_rank_value, &rank_text(d.global_rank));
            tree.set_text(self.country_rank_value, &rank_text(d.country_rank));
            tree.set_text(self.medal_value, &thousands(d.medal_count as i64));
            tree.set_text(self.pp_value, &format_pp_number(d.total_pp));
            tree.set_text(self.play_time_value, &format_play_time(d.play_time_seconds));
            for (i, &g) in self.grade_counts.iter().enumerate() {
                tree.set_text(g, &thousands(d.grade_counts[i] as i64));
            }
            // lazer: ExtendedDetails.updateStatistics (the panel hides itself without statistics)
            let ext_texts = [
                thousands(d.ranked_score as i64),
                format_accuracy(d.accuracy),
                thousands(d.play_count as i64),
                thousands(d.total_score as i64),
                thousands(d.total_hits as i64),
                thousands(hits_per_play(d.total_hits, d.play_count) as i64),
                thousands(d.max_combo as i64),
                thousands(d.replays_watched as i64),
            ];
            for (i, &v) in self.ext_values.iter().enumerate() {
                tree.set_text(v, &ext_texts[i]);
            }
            tree.set_alpha(self.ext_panel, 1.0);
            tree.set_text(self.followers_value, &thousands(d.follower_count as i64));
            tree.set_text(self.mapping_value, &thousands(d.mapping_follower_count as i64));
            tree.set_text(self.level_text, &d.level.to_string());
            tree.set_width(self.level_progress_fill, d.level_progress as f32 / 100.0);
            tree.set_text(self.level_progress_text, &format!("{}%", d.level_progress));
            tree.set_text(self.join_date_text, &d.join_date_ms.map(|ms| humanize(ms, crate::song_select::humanize::current_now_ms())).unwrap_or_default());
            self.message_content_alpha(tree, Some(d.is_other_user));
            // the rank graph: lazers rank history when there is one; locally the pp-over-time line stands in
            // (shortcut: pp line in the rank graph's slot, upgrade when local ranks exist - they cannot, offline)
            let (graph_values, graph_points) = {
                let heights = rank_graph_heights(&d.rank_history);
                if heights.len() > 1 {
                    let points = (0..heights.len()).filter_map(|i| rank_graph_tooltip_content(&d.rank_history, i)).collect::<Vec<_>>();
                    (heights, points)
                } else {
                    (
                        d.pp_over_time.iter().map(|&(_, v)| v as f32).collect::<Vec<f32>>(),
                        d.pp_over_time.iter().map(|&(end_ms, v)| pp_tooltip_content(v, end_ms)).collect::<Vec<_>>(),
                    )
                }
            };
            if *self.rank_graph.hover.values.borrow() != graph_values {
                self.rank_graph.set_values(tree, graph_values, graph_points);
            }
            let plays = d.plays_per_month.clone();
            let best_len = d.best.len();
            let recent_len = d.recent.len();
            tree.set_text(self.best_counter, &thousands(self.data.as_ref().and_then(|d| d.best_total).unwrap_or(best_len) as i64));
            tree.set_text(self.recent_counter, &thousands(recent_len as i64));
            self.build_history_ticks(tree, &plays);
            self.best_visible = INITIAL_ITEMS.min(best_len);
            self.recent_visible = INITIAL_ITEMS.min(recent_len);
            self.rebuild_rows(tree, input, ProfileSectionKind::Ranks);
            self.rebuild_rows(tree, input, ProfileSectionKind::Recent);
            tree.apply_op(self.loading, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
        }
        self.scroll.scroll_to(tree, 0.0, false);
        self.shared.active_tab.set(0);
        self.redraw_tabs(tree);
    }

    /// lazers message/actions visibility: both hide for the local user (oneself), show for anyone else.
    pub(super) fn message_content_alpha(&self, tree: &mut Tree, is_other: Option<bool>) {
        let alpha = if is_other == Some(true) { 1.0 } else { 0.0 };
        tree.set_alpha(self.message_content, alpha);
        tree.set_alpha(self.actions_button, alpha);
    }

    /// Back to the pre-user header state: the cover, avatar and flag loads restart with the next user.
    pub(super) fn reset_header_loads(&mut self, tree: &mut Tree) {
        if let Some(cover) = self.cover_node.take() {
            tree.remove(cover);
        }
        if let Some(avatar) = self.avatar_node.take() {
            tree.remove(avatar);
        }
        tree.set_alpha(self.cover_wrapper, 0.0);
        tree.set_alpha(self.flag_wrapper, 0.0);
        self.cover_stage = 0;
        self.avatar_stage = 0;
        self.flag_stage = 0;
    }

    /// The cover/avatar/flag delayed loads, driven by the clock (`ModelBackedDrawable`'s wrappers).
    /// The delays are lazers (`CoverBackground` 0 with its 1000ms wrapper fade and the cover's own 400ms fade,
    /// `UpdateableAvatar` 200, `UpdateableFlag` 0); the load-completion offsets are measured from the oracle's
    /// 300ms snapshot (the rig's `COVER_WRAPPER_DELAY_MS` etc. in the oracle test).
    pub(super) fn update_header_loads(&mut self, tree: &mut Tree) {
        if self.data.is_none() {
            return;
        }
        if self.cover_stage == 0 {
            self.cover_stage = 1;
            // the wrapper's fade (1000ms) and the cover's own fade (400ms) start offset like the async loads do
            let s = tree.delay(self.cover_wrapper, COVER_WRAPPER_DELAY_MS);
            tree.seq_append_op(s, Op::FadeInFromZero { duration: 1000.0, easing: Easing::OutQuint });
            let cover = named(tree, self.cover_wrapper, "Cover");
            rel_both(tree, cover);
            tree.set_alpha(cover, 0.0);
            tree.set_alpha(self.cover_wrapper, 0.0);
            let cover_box = fill_box(tree, cover);
            tree.set_colour(cover_box, ColourInfo::gradient_vertical(SrgbColour(Color4::new(0.0, 0.0, 0.0, 0.1)), SrgbColour(Color4::new(0.0, 0.0, 0.0, 0.75))));
            let s = tree.delay(cover, COVER_FADE_DELAY_MS);
            tree.seq_append_op(s, Op::FadeInFromZero { duration: 400.0, easing: Easing::OutQuint });
            self.cover_node = Some(cover);
            self.cover_stage = 2;
        }
        if self.flag_stage == 0 {
            self.flag_stage = 1;
            let s = tree.delay(self.flag_wrapper, FLAG_WRAPPER_DELAY_MS);
            tree.seq_append_op(s, Op::FadeInFromZero { duration: 1000.0, easing: Easing::OutQuint });
            self.flag_stage = 2;
        }
        match self.avatar_stage {
            0 => {
                self.avatar_since = self.now;
                self.avatar_stage = 1;
            }
            1 if self.now - self.avatar_since >= AVATAR_LOAD_DELAY_MS => {
                // `DrawableAvatar` with no online picture: the empty 128x128 texture (lazer's failed online load)
                let a = tree.add(self.avatar_wrapper, Kind::Sprite);
                tree.set_type_name(a, "DrawableAvatar");
                tree.set_texture(a, Some(avatar_empty_texture()));
                rel_both(tree, a);
                anchor_origin(tree, a, Anchor::CENTRE);
                tree.set_fill_mode(a, FillMode::Fit);
                tree.apply_op(a, Op::FadeInFromZero { duration: 300.0, easing: Easing::OutQuint });
                tree.apply_op(self.avatar_wrapper, Op::FadeInFromZero { duration: 1000.0, easing: Easing::OutQuint });
                self.avatar_node = Some(a);
                self.avatar_stage = 2;
            }
            _ => {}
        }
    }
}

/// lazer: `ProfileValueDisplay` (title 12 over content 16 Light, or 30 Regular when `large`; a minimum-width
/// empty container gives the flow its floor). Returns the display and its content text.
pub(super) fn profile_value_display(tree: &mut Tree, parent: NodeId, title: &str, large: bool, minimum_width: f32, p: OverlayColourProvider) -> (NodeId, NodeId) {
    let root = named(tree, parent, "ProfileValueDisplay");
    tree.set_auto_size_axes(root, Axes::BOTH);
    let content = profile_value_display_into(tree, root, title, large, minimum_width, p);
    (root, content)
}

pub(super) fn profile_value_display_into(tree: &mut Tree, root: NodeId, title: &str, large: bool, minimum_width: f32, p: OverlayColourProvider) -> NodeId {
    let flow = vflow_auto(tree, root);
    tree.set_type_name(flow, "FillFlowContainer");
    let title_text = osu_text(tree, flow, title, font(12.0, FontWeight::Regular, false));
    tree.set_colour(title_text, col(p.content1()));
    let content = osu_text(tree, flow, "", font(if large { 30.0 } else { 16.0 }, if large { FontWeight::Regular } else { FontWeight::Light }, false));
    tree.set_type_name(content, "ContentText");
    tree.set_colour(content, col(p.content2()));
    let min_host = tree.add(flow, Kind::Container);
    tree.set_width(min_host, minimum_width);
    content
}

/// lazer: `MainDetails.ScoreRankInfo`: a 44-wide column with the grade's rank badge (22 high) over its count.
pub(super) fn score_rank_info(tree: &mut Tree, parent: NodeId, rank: ScoreRank, fixups: &Fixups) -> NodeId {
    let root = named(tree, parent, "ScoreRankInfo");
    tree.set_auto_size_axes(root, Axes::BOTH);
    let flow = tree.add(root, Kind::FillFlow);
    tree.set_type_name(flow, "FillFlowContainer");
    tree.set_direction(flow, FillDirection::Vertical);
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_width(flow, 44.0);
    let badge = DrawableRank::new(tree, flow, rank, fixups);
    tree.set_relative_size_axes(badge.root, Axes::X);
    tree.set_width(badge.root, 1.0);
    tree.set_height(badge.root, 22.0);
    let count = osu_text(tree, flow, "0", font(12.0, FontWeight::Bold, false));
    tree.set_anchor(count, Anchor::TOP_CENTRE);
    tree.set_origin(count, Anchor::TOP_CENTRE);
    count
}

/// A plain `HoverClickSounds` node sized to its parent (the profile header's buttons carry no hover playback here;
/// shortcut: hover fades and click sounds, upgrade when the overlay gets a hover session like the results screen's).
pub(super) fn plain_hover_sounds(tree: &mut Tree, parent: NodeId) -> NodeId {
    let s = named(tree, parent, "HoverClickSounds");
    rel_both(tree, s);
    s
}

/// lazer: `ProfileHeaderButton` + `ProfileHeaderStatisticsButton`: the 40-high pill (Background6) with a centred
/// icon (50x14) and bold value. Returns the button and the value text.
pub(super) fn profile_statistics_button(tree: &mut Tree, parent: NodeId, type_name: &'static str, p: OverlayColourProvider, glyph: Option<Texture>) -> (NodeId, NodeId) {
    let root = named(tree, parent, type_name);
    tree.set_auto_size_axes(root, Axes::X);
    tree.set_height(root, 40.0);
    plain_hover_sounds(tree, root);
    let content_out = tree.add(root, Kind::Container);
    tree.set_auto_size_axes(content_out, Axes::X);
    tree.set_relative_size_axes(content_out, Axes::Y);
    tree.set_height(content_out, 1.0);
    let circle = named(tree, content_out, "CircularContainer");
    tree.set_masking(circle, true);
    tree.set_corner_radius(circle, 20.0);
    tree.set_auto_size_axes(circle, Axes::X);
    tree.set_relative_size_axes(circle, Axes::Y);
    tree.set_height(circle, 1.0);
    let bg = fill_box(tree, circle);
    tree.set_colour(bg, col(p.background6()));
    let content = tree.add(circle, Kind::Container);
    tree.set_auto_size_axes(content, Axes::X);
    tree.set_relative_size_axes(content, Axes::Y);
    tree.set_height(content, 1.0);
    tree.set_padding(content, pad(0.0, 10.0, 0.0, 10.0));
    let flow = hflow_auto(tree, content);
    tree.set_auto_size_axes(flow, Axes::X);
    tree.set_type_name(flow, "FillFlowContainer");
    tree.set_anchor(flow, Anchor::CENTRE);
    tree.set_origin(flow, Anchor::CENTRE);
    tree.set_relative_size_axes(flow, Axes::Y);
    tree.set_height(flow, 1.0);
    let icon_box = tree.add(flow, Kind::Container);
    tree.set_auto_size_axes(icon_box, Axes::BOTH);
    anchor_origin(tree, icon_box, Anchor::CENTRE_LEFT);
    let icon = osu_ui::icons::add_sprite_icon(tree, icon_box, glyph);
    tree.set_size(icon, v2(50.0, 14.0));
    anchor_origin(tree, icon, Anchor::CENTRE_LEFT);
    tree.set_fill_mode(icon, FillMode::Fit);
    let value = osu_text(tree, flow, "0", font(14.0, FontWeight::Bold, false));
    tree.set_anchor(value, Anchor::CENTRE_LEFT);
    tree.set_origin(value, Anchor::CENTRE_LEFT);
    tree.set_margin(value, pad(0.0, 10.0, 0.0, 0.0));
    (root, value)
}

/// lazer: `MessageUserButton`: the pill with only the envelope icon (its content hides for the local user).
/// Returns the button and its content container (the alpha the local/self state drives).
pub(super) fn profile_message_button(tree: &mut Tree, parent: NodeId, p: OverlayColourProvider, glyph: Option<Texture>) -> (NodeId, NodeId) {
    let root = named(tree, parent, "MessageUserButton");
    tree.set_auto_size_axes(root, Axes::X);
    tree.set_height(root, 40.0);
    plain_hover_sounds(tree, root);
    let content_out = tree.add(root, Kind::Container);
    tree.set_auto_size_axes(content_out, Axes::X);
    tree.set_relative_size_axes(content_out, Axes::Y);
    tree.set_height(content_out, 1.0);
    let circle = named(tree, content_out, "CircularContainer");
    tree.set_masking(circle, true);
    tree.set_corner_radius(circle, 20.0);
    tree.set_auto_size_axes(circle, Axes::X);
    tree.set_relative_size_axes(circle, Axes::Y);
    tree.set_height(circle, 1.0);
    let bg = fill_box(tree, circle);
    tree.set_colour(bg, col(p.background6()));
    let content = tree.add(circle, Kind::Container);
    tree.set_auto_size_axes(content, Axes::X);
    tree.set_relative_size_axes(content, Axes::Y);
    tree.set_height(content, 1.0);
    tree.set_padding(content, pad(0.0, 10.0, 0.0, 10.0));
    let icon = osu_ui::icons::add_sprite_icon(tree, content, glyph);
    tree.set_size(icon, v2(50.0, 14.0));
    anchor_origin(tree, icon, Anchor::CENTRE_LEFT);
    tree.set_fill_mode(icon, FillMode::Fit);
    (root, content)
}

/// lazer: `ProfileActionsButton` (via `UserActionsButton`): the 40px circle (Background2) with the ellipsis icon.
/// Returns the button (hidden for the local user, as lazer hides it for oneself).
pub(super) fn profile_actions_button(tree: &mut Tree, parent: NodeId, p: OverlayColourProvider, glyph: Option<Texture>) -> NodeId {
    let root = named(tree, parent, "UserActionsButton");
    tree.set_size(root, v2(40.0, 40.0));
    tree.set_masking(root, true);
    tree.set_corner_radius(root, 20.0);
    plain_hover_sounds(tree, root);
    let content_out = tree.add(root, Kind::Container);
    rel_both(tree, content_out);
    let circle = named(tree, content_out, "CircularContainer");
    tree.set_masking(circle, true);
    tree.set_corner_radius(circle, 20.0);
    rel_both(tree, circle);
    let bg = fill_box(tree, circle);
    tree.set_colour(bg, col(p.background2()));
    let icon = osu_ui::icons::add_sprite_icon(tree, circle, glyph);
    tree.set_size(icon, v2(12.0, 12.0));
    anchor_origin(tree, icon, Anchor::CENTRE);
    icon
}

/// lazer: `ToggleCoverButton`: the 30px circle (Background2) with a chevron that flips with the cover state.
/// Clicking toggles the cover (250px, avatar 120, flow spacing 20) over 500ms `OutQuint` (`updateCoverState`).
#[allow(clippy::too_many_arguments)]
pub(super) fn header_toggle_button(tree: &mut Tree, input: &mut InputManager, shared: &Rc<Shared>, parent: NodeId, p: OverlayColourProvider, cover_root: NodeId, cover_wrapper: NodeId, avatar_root: NodeId, top_flow: NodeId, glyph: Option<Texture>) -> (NodeId, NodeId) {
    let root = named(tree, parent, "ToggleCoverButton");
    tree.set_size(root, v2(30.0, 30.0));
    tree.set_anchor(root, Anchor::CENTRE_RIGHT);
    tree.set_origin(root, Anchor::CENTRE_RIGHT);
    tree.set_margin(root, pad(0.0, 10.0, 0.0, 0.0));
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    plain_hover_sounds(tree, root);
    let content_out = tree.add(root, Kind::Container);
    tree.set_auto_size_axes(content_out, Axes::X);
    tree.set_relative_size_axes(content_out, Axes::Y);
    tree.set_height(content_out, 1.0);
    let circle = named(tree, content_out, "CircularContainer");
    tree.set_masking(circle, true);
    tree.set_corner_radius(circle, 15.0);
    tree.set_auto_size_axes(circle, Axes::X);
    tree.set_relative_size_axes(circle, Axes::Y);
    tree.set_height(circle, 1.0);
    let bg = fill_box(tree, circle);
    tree.set_colour(bg, col(p.background2()));
    let content = tree.add(circle, Kind::Container);
    tree.set_auto_size_axes(content, Axes::X);
    tree.set_relative_size_axes(content, Axes::Y);
    tree.set_height(content, 1.0);
    tree.set_padding(content, pad(0.0, 10.0, 0.0, 10.0));
    let icon = osu_ui::icons::add_sprite_icon(tree, content, glyph);
    tree.set_size(icon, v2(10.5, 12.0));
    anchor_origin(tree, icon, Anchor::CENTRE);
    tree.set_scale(icon, v2(1.0, -1.0));
    {
        let sh = shared.clone();
        input.set_handler(
            root,
            Box::new(move |tree, _ctx, ev| match &ev.kind {
                EventKind::Click { button: MouseButton::Left, .. } => {
                    let expanded = !sh.cover_expanded.get();
                    sh.cover_expanded.set(expanded);
                    tree.apply_op(cover_root, Op::ResizeHeightTo { height: if expanded { COVER_EXPANDED_HEIGHT } else { 0.0 }, duration: 500.0, easing: Easing::OutQuint });
                    if expanded {
                        tree.apply_op(cover_wrapper, Op::FadeIn { duration: 500.0, easing: Easing::OutQuint });
                    } else {
                        tree.apply_op(cover_wrapper, Op::FadeOut { duration: 500.0, easing: Easing::InQuint });
                    }
                    let avatar_size = if expanded { AVATAR_EXPANDED_SIZE } else { AVATAR_COLLAPSED_SIZE };
                    tree.apply_op(avatar_root, Op::ResizeTo { size: v2(avatar_size, avatar_size), duration: 500.0, easing: Easing::OutQuint });
                    // shortcut: the corner radius animates in lazer (40 <-> 20 over the same 500ms); no CornerRadiusTo op exists yet
                    tree.set_corner_radius(avatar_root, if expanded { 40.0 } else { 20.0 });
                    tree.apply_op(top_flow, Op::SpacingTo { spacing: v2(if expanded { 20.0 } else { 10.0 }, 0.0), duration: 500.0, easing: Easing::OutQuint });
                    tree.apply_op(icon, Op::ScaleTo { scale: v2(1.0, if expanded { -1.0 } else { 1.0 }), duration: 300.0, easing: Easing::OutQuint });
                    true
                }
                _ => false,
            }),
        );
    }
    (root, icon)
}

/// lazer: `BottomHeaderContainer`'s link rows: "Joined <date>", the contribution counts as links. The second row
/// (location/interests/socials) has no local data, so it stays hidden (alpha 0) as lazer leaves it then.
/// Returns the `DrawableDate` node (its text is set with the data).
pub(super) fn build_bottom_bar(tree: &mut Tree, parent: NodeId, p: OverlayColourProvider, shared: &Rc<Shared>) -> NodeId {
    let _ = shared;
    let f12 = font(12.0, FontWeight::Regular, false);
    let top_flow = tree.add_text_flow(parent, "LinkFlowContainer");
    tree.set_type_name(top_flow.inner, "LinkFlow");
    tree.set_relative_size_axes(top_flow.outer, Axes::X);
    tree.set_width(top_flow.outer, 1.0);
    tree.set_text_flow_auto_size_axes(top_flow, Axes::Y);
    crate::text::osu_text_flow_add_text(tree, top_flow, "Joined ", &f12, None);
    // the join date as an arbitrary drawable (`topLinkContainer.AddText(new DrawableDate(...), embolden)` is a single node in lazer;
    // its embolden is the date drawables' own bold-free style here: lazer's DrawableDate defaults to regular, the embolden applies Bold)
    let join_date_text = osu_text(tree, top_flow.inner, "", font(12.0, FontWeight::Bold, false));
    tree.set_type_name(join_date_text, "DrawableDate");
    let spacer = |tree: &mut Tree| {
        let wrapper = tree.text_flow_add_arbitrary_drawable(top_flow);
        let inner = tree.add(wrapper, Kind::Container);
        tree.set_width(inner, 15.0);
        wrapper
    };
    spacer(tree);
    crate::text::osu_text_flow_add_text(tree, top_flow, "Contributed ", &f12, None);
    let forum_words = crate::text::osu_text_flow_add_text(tree, top_flow, "0 forum posts", &f12, Some(FontWeight::Bold));
    for &w in &forum_words {
        tree.set_colour(w, col(p.light2()));
    }
    add_link_compiler(tree, top_flow, &forum_words);
    spacer(tree);
    crate::text::osu_text_flow_add_text(tree, top_flow, "Posted ", &f12, None);
    let comment_words = crate::text::osu_text_flow_add_text(tree, top_flow, "0 comments", &f12, Some(FontWeight::Bold));
    for &w in &comment_words {
        tree.set_colour(w, col(p.light2()));
    }
    add_link_compiler(tree, top_flow, &comment_words);
    // the info row: no location, interests, occupation or socials locally (hidden, as lazer leaves it then)
    let bottom_flow = tree.add_text_flow(parent, "LinkFlowContainer");
    tree.set_type_name(bottom_flow.inner, "LinkFlow");
    tree.set_relative_size_axes(bottom_flow.outer, Axes::X);
    tree.set_width(bottom_flow.outer, 1.0);
    tree.set_text_flow_auto_size_axes(bottom_flow, Axes::Y);
    tree.set_alpha(bottom_flow.outer, 0.0);
    join_date_text
}

/// lazer: `LinkFlowContainer.AddLink`'s `DrawableLinkCompiler` over the link's words (left out of the flow layout).
pub(super) fn add_link_compiler(tree: &mut Tree, flow: TextFlow, _words: &[NodeId]) {
    let compiler = named(tree, flow.inner, "DrawableLinkCompiler");
    tree.set_relative_size_axes(compiler, Axes::BOTH);
    tree.set_size(compiler, v2(1.0, 1.0));
    let sounds = named(tree, compiler, "LinkHoverSounds");
    tree.set_relative_size_axes(sounds, Axes::BOTH);
    tree.set_size(sounds, v2(1.0, 1.0));
    let content = tree.add(compiler, Kind::Container);
    tree.set_relative_size_axes(content, Axes::BOTH);
    tree.set_size(content, v2(1.0, 1.0));
    let _ = content;
}
