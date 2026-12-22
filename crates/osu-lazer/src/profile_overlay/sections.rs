//! The overlay's sections (ranks, recent, history) and their score rows, split out of `profile_overlay.rs` (size limit).
//!
//! lazer: osu.Game/Overlays/Profile/ProfileSection.cs, Sections/ProfileSubsection.cs, Sections/ProfileSubsectionHeader.cs,
//! Sections/CounterPill.cs, Sections/ShowMoreButton.cs, Sections/Ranks/DrawableProfileScore.cs,
//! Sections/Ranks/DrawableProfileWeightedScore.cs, Sections/Historical/UserHistoryGraph.cs

use super::*;

/// A `ProfileSection`: the Background4 card, its title with the Highlight1 underscore, and the padded content flow.
pub(super) fn section_shell(tree: &mut Tree, parent: NodeId, title: &str, p: OverlayColourProvider) -> (NodeId, NodeId) {
    let root = named(tree, parent, "ProfileSection");
    rel_x(tree, root);
    tree.set_auto_size_axes(root, Axes::Y);
    let bg_host = tree.add(root, Kind::Container);
    tree.set_relative_size_axes(bg_host, Axes::BOTH);
    tree.set_width(bg_host, 1.0);
    tree.set_height(bg_host, 1.0);
    tree.set_masking(bg_host, true);
    tree.set_corner_radius(bg_host, 10.0);
    tree.set_edge_effect(bg_host, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 3.0, roundness: 0.0, offset: v2(0.0, 1.0), colour: Color4::new(0.0, 0.0, 0.0, 0.25), hollow: false });
    let bg = fill_box(tree, bg_host);
    tree.set_colour(bg, col(p.background4()));
    let flow = vflow(tree, root, "FillFlowContainer");
    // the title block: margins horizontal 40 (50 - 10), top 20, bottom 20
    let title_host = tree.add(flow, Kind::Container);
    tree.set_auto_size_axes(title_host, Axes::BOTH);
    tree.set_margin(title_host, pad(20.0, SECTION_PADDING, 20.0, SECTION_PADDING));
    let title_flow = vflow_auto(tree, title_host);
    let title_text = osu_text(tree, title_flow, title, font(16.0, FontWeight::Bold, false));
    let _ = title_text;
    let underscore = tree.add(title_flow, Kind::Box);
    rel_x(tree, underscore);
    tree.set_height(underscore, 2.0);
    tree.set_margin(underscore, pad(4.0, 0.0, 0.0, 0.0));
    tree.set_colour(underscore, col(p.highlight1()));
    let content_flow = vflow(tree, flow, "ReverseChildIDFillFlowContainer");
    tree.set_padding(content_flow, pad(0.0, SECTION_PADDING, 20.0, SECTION_PADDING));
    (root, content_flow)
}

/// `ProfileSubsectionHeader` + counter pill, in `flow`.
pub(super) fn subsection_header(tree: &mut Tree, flow: NodeId, title: &str, count: Option<&str>, p: OverlayColourProvider, fixups: &Fixups) -> Option<NodeId> {
    let header = tree.add(flow, Kind::Container);
    tree.set_type_name(header, "ProfileSubsectionHeader");
    tree.set_auto_size_axes(header, Axes::BOTH);
    tree.set_padding(header, pad(10.0, 0.0, 10.0, 0.0));
    // lazer: ProfileSubsectionHeader.load: the bar is a sibling of the text flow (not inside it)
    let bar_host = tree.add(header, Kind::Container);
    tree.set_type_name(bar_host, "CircularContainer");
    tree.set_relative_size_axes(bar_host, Axes::Y);
    tree.set_height(bar_host, 0.65);
    tree.set_width(bar_host, 3.0);
    tree.set_masking(bar_host, true);
    tree.set_corner_radius(bar_host, 1.5);
    tree.set_anchor(bar_host, Anchor::CENTRE_LEFT);
    tree.set_origin(bar_host, Anchor::CENTRE_RIGHT);
    tree.set_margin(bar_host, pad(0.0, 10.0, 0.0, 0.0));
    let bar = fill_box(tree, bar_host);
    tree.set_colour(bar, col(p.highlight1()));
    let row = hflow_auto(tree, header);
    tree.set_spacing(row, v2(10.0, 0.0));
    let text = osu_text(tree, row, title, font(14.0, FontWeight::Bold, false));
    anchor_origin(tree, text, Anchor::CENTRE_LEFT);
    let _ = text;
    let counter = count.map(|c| {
        let pill = tree.add(row, Kind::Container);
        tree.set_type_name(pill, "CounterPill");
        tree.set_auto_size_axes(pill, Axes::BOTH);
        tree.set_masking(pill, true);
        anchor_origin(tree, pill, Anchor::CENTRE_LEFT);
        let bg = fill_box(tree, pill);
        tree.set_colour(bg, col(p.background6()));
        let t = osu_text(tree, pill, c, font(11.2, FontWeight::Bold, false));
        anchor_origin(tree, t, Anchor::CENTRE);
        tree.set_margin(t, pad(0.0, 10.0, 1.0, 10.0));
        tree.set_colour(t, col(p.foreground1()));
        fixups.circulars.add(pill);
        pill
    });
    // the counter text node is the pill's text child (updated by set_data through the stored node)
    counter.and_then(|pill| tree.node(pill).children.iter().copied().find(|&c| tree.node(c).text.is_some()))
}

/// `ShowMoreButton.ChevronIcon`: a 7.5px `FontAwesome.Solid.ChevronDown` sprite (U+F078, loaded into
/// `Glyphs.chevron_down`), `Foreground1` at rest.
pub(super) fn chevron_icon(tree: &mut Tree, parent: NodeId, glyph: Option<Texture>, p: OverlayColourProvider) -> NodeId {
    let icon = osu_ui::icons::add_sprite_icon(tree, parent, glyph);
    tree.set_type_name(icon, "ChevronIcon");
    anchor_origin(tree, icon, Anchor::CENTRE);
    tree.set_size(icon, v2(CHEVRON_SIZE, CHEVRON_SIZE));
    tree.set_colour(icon, col(p.foreground1()));
    icon
}

/// `ShowMoreButton`: the centred pill under a paginated list, with a chevron on each side of the text.
/// Returns the button and its `textContainer` (the loading fade targets it).
pub(super) fn show_more_button(tree: &mut Tree, input: &mut InputManager, parent: NodeId, section: ProfileSectionKind, p: OverlayColourProvider, shared: &Rc<Shared>, textures: &ResultsTextures) -> (NodeId, NodeId) {
    let button = tree.add(parent, Kind::Container);
    tree.set_type_name(button, "ShowMoreButton");
    tree.set_auto_size_axes(button, Axes::BOTH);
    anchor_origin(tree, button, Anchor::TOP_CENTRE);
    tree.set_margin(button, pad(10.0, 0.0, 0.0, 0.0));
    tree.set_alpha(button, 0.0);
    // lazer: LoadingButton.load: HoverClickSounds (a sample-only drawable), then the content container
    let sounds = tree.add(button, Kind::Container);
    tree.set_type_name(sounds, "HoverClickSounds");
    tree.set_relative_size_axes(sounds, Axes::BOTH);
    tree.set_width(sounds, 1.0);
    tree.set_height(sounds, 1.0);
    let content = tree.add(button, Kind::Container);
    tree.set_auto_size_axes(content, Axes::BOTH);
    let pill = tree.add(content, Kind::Container);
    tree.set_type_name(pill, "CircularContainer");
    tree.set_auto_size_axes(pill, Axes::BOTH);
    // lazer: CircularContainer rounds to half its smaller side. The pill is the 12 px text line plus 5 px above
    // and below, 22 px tall, so the radius is 11; a larger one clips the text here, where lazer clamps it.
    tree.set_masking(pill, true);
    tree.set_corner_radius(pill, 11.0);
    let bg = fill_box(tree, pill);
    tree.set_colour(bg, col(p.background2()));
    // `textContainer`: centred horizontal flow, spacing 10, margins horizontal 20 / vertical 5, always present
    let text_container = tree.add(pill, Kind::FillFlow);
    tree.set_type_name(text_container, "FillFlowContainer");
    tree.set_always_present(text_container, true);
    anchor_origin(tree, text_container, Anchor::CENTRE);
    tree.set_auto_size_axes(text_container, Axes::BOTH);
    tree.set_direction(text_container, FillDirection::Horizontal);
    tree.set_spacing(text_container, v2(10.0, 10.0));
    tree.set_margin(text_container, pad(5.0, 20.0, 5.0, 20.0));
    let left_icon = chevron_icon(tree, text_container, textures.glyphs.chevron_down.clone(), p);
    let text = osu_text(tree, text_container, "SHOW MORE", font(12.0, FontWeight::SemiBold, false));
    anchor_origin(tree, text, Anchor::CENTRE);
    let right_icon = chevron_icon(tree, text_container, textures.glyphs.chevron_down.clone(), p);
    tree.set_input(button, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let sh = shared.clone();
    let (bg_node, idle, hover) = (bg, p.background2(), p.background1());
    let (icons, icon_idle, icon_hover) = ([left_icon, right_icon], p.foreground1(), p.light1());
    input.set_handler(
        button,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            EventKind::Click { button: MouseButton::Left, .. } => {
                // `LoadingButton` starts loading: `OnLoadStarted` fades the text container out (200ms, OutQuint)
                tree.apply_op(text_container, Op::FadeOut { duration: SHOW_MORE_FADE_MS, easing: Easing::OutQuint });
                sh.show_more.borrow_mut().push(section);
                true
            }
            EventKind::Hover => {
                tree.apply_op(bg_node, Op::FadeColour { colour: col(hover), duration: SHOW_MORE_FADE_MS, easing: Easing::OutQuint });
                // `ShowMoreButton.OnHover`: both chevrons take the hovered state
                for icon in icons {
                    tree.apply_op(icon, Op::FadeColour { colour: col(icon_hover), duration: SHOW_MORE_FADE_MS, easing: Easing::OutQuint });
                }
                false
            }
            EventKind::HoverLost => {
                tree.apply_op(bg_node, Op::FadeColour { colour: col(idle), duration: SHOW_MORE_FADE_MS, easing: Easing::OutQuint });
                for icon in icons {
                    tree.apply_op(icon, Op::FadeColour { colour: col(icon_idle), duration: SHOW_MORE_FADE_MS, easing: Easing::OutQuint });
                }
                false
            }
            _ => false,
        }),
    );
    (button, text_container)
}

pub(super) fn build_ranks_section(tree: &mut Tree, input: &mut InputManager, shared: &Rc<Shared>, page: NodeId, p: OverlayColourProvider, fixups: &Fixups, textures: &ResultsTextures) -> (NodeId, NodeId, NodeId, NodeId, NodeId) {
    let (root, flow) = section_shell(tree, page, ProfileSectionKind::Ranks.title(), p);
    let sub = vflow(tree, flow, "PaginatedScoreContainer");
    let counter = subsection_header(tree, sub, "Best Performance", Some(""), p, fixups).unwrap_or(sub);
    // lazer: PaginatedProfileSubsection.CreateContent: more button, "missing" text (hidden), then the items
    let content = vflow(tree, sub, "FillFlowContainer");
    // `ItemsContainer` is created first (so it lays out first) but has `Depth = float.MinValue` (listed last)
    let rows = vflow(tree, content, "ReverseChildIDFillFlowContainer");
    tree.set_spacing(rows, v2(0.0, 2.0));
    let (more, more_text) = show_more_button(tree, input, content, ProfileSectionKind::Ranks, p, shared, textures);
    tree.change_child_depth(rows, f32::MIN);
    (root, rows, more, more_text, counter)
}

pub(super) fn build_recent_section(tree: &mut Tree, input: &mut InputManager, shared: &Rc<Shared>, page: NodeId, p: OverlayColourProvider, fixups: &Fixups, textures: &ResultsTextures) -> (NodeId, NodeId, NodeId, NodeId, NodeId) {
    let (root, flow) = section_shell(tree, page, ProfileSectionKind::Recent.title(), p);
    let sub = vflow(tree, flow, "FillFlowContainer");
    let counter = subsection_header(tree, sub, "Recent plays", Some(""), p, fixups).unwrap_or(sub);
    let content = vflow(tree, sub, "FillFlowContainer");
    // `ItemsContainer` is created first (so it lays out first) but has `Depth = float.MinValue` (listed last)
    let rows = vflow(tree, content, "ReverseChildIDFillFlowContainer");
    tree.set_spacing(rows, v2(0.0, 2.0));
    let (more, more_text) = show_more_button(tree, input, content, ProfileSectionKind::Recent, p, shared, textures);
    tree.change_child_depth(rows, f32::MIN);
    (root, rows, more, more_text, counter)
}

pub(super) fn build_history_section(tree: &mut Tree, input: &mut InputManager, page: NodeId, p: OverlayColourProvider) -> (NodeId, NodeId, Graph, (NodeId, NodeId, NodeId, NodeId)) {
    let (root, flow) = section_shell(tree, page, ProfileSectionKind::Historical.title(), p);
    let sub = vflow(tree, flow, "PlayHistorySubsection");
    // no counter (CounterVisibilityState.AlwaysHidden)
    let _ = subsection_header(tree, sub, "Play History", None, p, &Fixups::default());
    let chart_host = tree.add(sub, Kind::Container);
    rel_x(tree, chart_host);
    tree.set_auto_size_axes(chart_host, Axes::Y);
    tree.set_padding(chart_host, pad(10.0, 40.0, 0.0, 20.0));
    let chart = named(tree, chart_host, "ProfileLineChart");
    rel_x(tree, chart);
    tree.set_height(chart, CHART_HEIGHT);
    // grid: row ticks | graph (row lines, column lines, graph); column ticks below the graph
    let grid = tree.add(chart, Kind::Grid);
    tree.measure_grid_once_per_frame(grid);
    tree.set_relative_size_axes(grid, Axes::BOTH);
    tree.set_width(grid, 1.0);
    tree.set_height(grid, 1.0);
    tree.set_grid_dimensions(grid, &[Dimension::DISTRIBUTED, Dimension::AUTO_SIZE], &[Dimension::AUTO_SIZE, Dimension::DISTRIBUTED]);
    let row_ticks = tree.add_grid_cell(grid, 0, 0, Kind::Container);
    tree.set_relative_size_axes(row_ticks, Axes::Y);
    tree.set_height(row_ticks, 1.0);
    tree.set_auto_size_axes(row_ticks, Axes::X);
    let graph_cell = tree.add_grid_cell(grid, 0, 1, Kind::Container);
    tree.set_relative_size_axes(graph_cell, Axes::BOTH);
    tree.set_width(graph_cell, 1.0);
    tree.set_height(graph_cell, 1.0);
    let lines_host = tree.add(graph_cell, Kind::Container);
    rel_both(tree, lines_host);
    let row_lines = tree.add(lines_host, Kind::Container);
    tree.set_relative_size_axes(row_lines, Axes::BOTH);
    tree.set_width(row_lines, 1.0);
    tree.set_height(row_lines, 1.0);
    let column_lines = tree.add(lines_host, Kind::Container);
    tree.set_relative_size_axes(column_lines, Axes::BOTH);
    tree.set_width(column_lines, 1.0);
    tree.set_height(column_lines, 1.0);
    let graph = Graph::new(tree, input, graph_cell, "UserHistoryGraph", p);
    let empty = tree.add_grid_cell(grid, 1, 0, Kind::Container);
    tree.set_type_name(empty, "EmptyDrawable");
    let column_ticks = tree.add_grid_cell(grid, 1, 1, Kind::Container);
    rel_x(tree, column_ticks);
    tree.set_auto_size_axes(column_ticks, Axes::Y);
    tree.set_padding(column_ticks, pad(10.0, 0.0, 0.0, 0.0));
    (root, chart, graph, (row_ticks, row_lines, column_ticks, column_lines))
}

/// One score row (`DrawableProfileScore`, weighted for the Ranks section).
#[allow(clippy::too_many_arguments)]
pub(super) fn build_row(
    tree: &mut Tree,
    input: &mut InputManager,
    parent: NodeId,
    row: &ProfileScoreRow,
    index: usize,
    weighted: bool,
    p: &OverlayColourProvider,
    textures: &ResultsTextures,
    fixups: &Fixups,
    shared: &Rc<Shared>,
) -> NodeId {
    let yellow = OsuColour::new().yellow;
    let root = named(tree, parent, if weighted { "DrawableProfileWeightedScore" } else { "DrawableProfileScore" });
    rel_x(tree, root);
    tree.set_height(root, ROW_HEIGHT);
    tree.set_input(root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    // lazer: ProfileItemContainer: Background2 idle, Background1 on hover (200ms); a background box, then the content container
    let bg_host = tree.add(root, Kind::Container);
    tree.set_type_name(bg_host, "ProfileItemContainer");
    tree.set_relative_size_axes(bg_host, Axes::BOTH);
    tree.set_width(bg_host, 1.0);
    tree.set_height(bg_host, 1.0);
    tree.set_masking(bg_host, true);
    tree.set_corner_radius(bg_host, 6.0);
    let bg = fill_box(tree, bg_host);
    tree.set_colour(bg, col(p.background2()));
    let item = tree.add(bg_host, Kind::Container);
    rel_both(tree, item);
    let (idle, hover) = (p.background2(), p.background1());
    {
        let bg_node = bg;
        let sh = shared.clone();
        input.set_handler(
            root,
            Box::new(move |tree, _ctx, ev| match &ev.kind {
                EventKind::Hover => {
                    tree.apply_op(bg_node, Op::FadeColour { colour: col(hover), duration: HOVER_MS, easing: Easing::OutQuint });
                    true
                }
                EventKind::HoverLost => {
                    tree.apply_op(bg_node, Op::FadeColour { colour: col(idle), duration: HOVER_MS, easing: Easing::OutQuint });
                    false
                }
                EventKind::Click { button: MouseButton::Left, .. } => {
                    if sh.shown.get() {
                        sh.events.borrow_mut().push(ProfileEvent::RowClicked { section: if weighted { ProfileSectionKind::Ranks } else { ProfileSectionKind::Recent }, index });
                    }
                    true
                }
                _ => false,
            }),
        );
    }
    // lazer: DrawableProfileScore.load: left content (padding left 20, right = the performance panel's width)
    let left = tree.add(item, Kind::Container);
    rel_both(tree, left);
    tree.set_padding(left, pad(0.0, PERFORMANCE_WIDTH, 0.0, 20.0));
    let left_flow = hflow_auto(tree, left);
    anchor_origin(tree, left_flow, Anchor::CENTRE_LEFT);
    tree.set_spacing(left_flow, v2(10.0, 0.0));
    // the rank pill (UpdateableRank's 50x20 slot)
    let rank_slot = tree.add(left_flow, Kind::Container);
    tree.set_type_name(rank_slot, "UpdateableRank");
    tree.set_size(rank_slot, v2(50.0, 20.0));
    anchor_origin(tree, rank_slot, Anchor::CENTRE_LEFT);
    let _rank = DrawableRank::new(tree, rank_slot, row.rank, fixups);
    let mid = vflow_auto(tree, left_flow);
    anchor_origin(tree, mid, Anchor::CENTRE_LEFT);
    tree.set_spacing(mid, v2(0.0, 2.0));
    // lazer: ScoreBeatmapMetadataContainer (a BeatmapMetadataContainer: hover sounds, then the text flow in a container)
    let metadata = tree.add(mid, Kind::Container);
    tree.set_type_name(metadata, "ScoreBeatmapMetadataContainer");
    tree.set_auto_size_axes(metadata, Axes::BOTH);
    let sounds = tree.add(metadata, Kind::Container);
    tree.set_type_name(sounds, "HoverClickSounds");
    rel_both(tree, sounds);
    let text_host = tree.add(metadata, Kind::Container);
    tree.set_auto_size_axes(text_host, Axes::BOTH);
    let title_flow = hflow_auto(tree, text_host);
    let title = osu_text(tree, title_flow, &row.title, font(14.0, FontWeight::SemiBold, true));
    anchor_origin(tree, title, Anchor::BOTTOM_LEFT);
    let by = osu_text(tree, title_flow, " by ", font(12.0, FontWeight::Regular, true));
    anchor_origin(tree, by, Anchor::BOTTOM_LEFT);
    let artist = osu_text(tree, title_flow, &row.artist, font(12.0, FontWeight::Regular, true));
    anchor_origin(tree, artist, Anchor::BOTTOM_LEFT);
    let small = hflow_auto(tree, mid);
    tree.set_spacing(small, v2(15.0, 0.0));
    let difficulty = osu_text(tree, small, &row.difficulty, font(12.0, FontWeight::Regular, false));
    tree.set_colour(difficulty, col(yellow));
    let date = osu_text(tree, small, &humanize(row.date_ms, crate::song_select::humanize::current_now_ms()), font(12.0, FontWeight::Regular, false));
    tree.set_type_name(date, "DrawableDate");
    tree.set_colour(date, col(p.foreground1()));
    if !row.source_label.is_empty() {
        // osu-rs: source label, not in lazer
        let source = osu_text(tree, small, &row.source_label, font(12.0, FontWeight::Regular, true));
        tree.set_colour(source, col(p.foreground1()));
    }
    // right: the right content and the mod icons, before the performance panel
    let right_flow = hflow_auto(tree, left);
    anchor_origin(tree, right_flow, Anchor::CENTRE_RIGHT);
    tree.set_auto_size_axes(right_flow, Axes::X);
    tree.set_relative_size_axes(right_flow, Axes::Y);
    tree.set_height(right_flow, 1.0);
    tree.set_spacing(right_flow, v2(15.0, 15.0));
    let right_host = tree.add(right_flow, Kind::Container);
    tree.set_auto_size_axes(right_host, Axes::X);
    tree.set_relative_size_axes(right_host, Axes::Y);
    tree.set_height(right_host, 1.0);
    tree.set_padding(right_host, pad(5.0, 10.0, 5.0, 10.0));
    anchor_origin(tree, right_host, Anchor::CENTRE_RIGHT);
    // lazer: DrawableProfileScore.CreateDrawableAccuracy
    let accuracy = |tree: &mut Tree, parent: NodeId| {
        let acc_host = tree.add(parent, Kind::Container);
        tree.set_width(acc_host, 65.0);
        tree.set_relative_size_axes(acc_host, Axes::Y);
        tree.set_height(acc_host, 1.0);
        let acc = osu_text(tree, acc_host, &format_accuracy(row.accuracy), font(14.0, FontWeight::Bold, true));
        anchor_origin(tree, acc, Anchor::CENTRE_LEFT);
        tree.set_colour(acc, col(yellow));
    };
    if weighted {
        // lazer: DrawableProfileWeightedScore.CreateRightContent: accuracy and weighted pp over the weight text
        let wcol = vflow_auto(tree, right_host);
        anchor_origin(tree, wcol, Anchor::CENTRE_LEFT);
        let top = hflow_auto(tree, wcol);
        tree.set_spacing(top, v2(10.0, 0.0));
        accuracy(tree, top);
        let wpp_host = tree.add(top, Kind::Container);
        tree.set_size(wpp_host, v2(50.0, 14.0));
        let _wpp = osu_text(tree, wpp_host, &row.pp.map(|pp| weighted_pp_text(pp, effective_weight(row, index))).unwrap_or_default(), font(14.0, FontWeight::Bold, true));
        // lazer: UsersStrings.ShowExtraTopRanksPpWeight "weighted {0}"
        let _weight = osu_text(tree, wcol, &format!("weighted {}", weight_percent_text(effective_weight(row, index))), font(12.0, FontWeight::Regular, false));
    } else {
        accuracy(tree, right_host);
    }
    let mods = hflow_auto(tree, right_flow);
    anchor_origin(tree, mods, Anchor::CENTRE_RIGHT);
    tree.set_spacing(mods, v2(2.0, 2.0));
    for acronym in &row.mods {
        let icon = mod_icon(tree, mods, textures, acronym, None);
        // lazer: ModIcon at Scale 0.35
        tree.set_scale(icon, v2(0.35, 0.35));
    }
    // the performance panel: the sheared Background3 block on the right 100px, pp centred in it
    let perf = tree.add(item, Kind::Container);
    tree.set_relative_size_axes(perf, Axes::Y);
    tree.set_height(perf, 1.0);
    tree.set_width(perf, PERFORMANCE_WIDTH);
    anchor_origin(tree, perf, Anchor::CENTRE_RIGHT);
    let top_half = tree.add(perf, Kind::Box);
    tree.set_anchor(top_half, Anchor::TOP_RIGHT);
    tree.set_origin(top_half, Anchor::TOP_RIGHT);
    tree.set_relative_size_axes(top_half, Axes::BOTH);
    tree.set_width(top_half, 1.0);
    tree.set_height(top_half, 0.5);
    tree.set_shear(top_half, v2(-0.45, 0.0));
    tree.set_edge_smoothness(top_half, v2(2.0, 0.0));
    tree.set_colour(top_half, col(p.background3()));
    let bottom_half = tree.add(perf, Kind::Box);
    tree.set_anchor(bottom_half, Anchor::TOP_RIGHT);
    tree.set_origin(bottom_half, Anchor::TOP_RIGHT);
    tree.set_relative_size_axes(bottom_half, Axes::BOTH);
    tree.set_width(bottom_half, 1.0);
    tree.set_height(bottom_half, -0.5);
    tree.set_relative_position_axes(bottom_half, Axes::Y);
    tree.set_y(bottom_half, 1.0);
    tree.set_shear(bottom_half, v2(0.45, 0.0));
    tree.set_edge_smoothness(bottom_half, v2(2.0, 0.0));
    tree.set_colour(bottom_half, col(p.background3()));
    let perf_text_host = tree.add(perf, Kind::Container);
    rel_both(tree, perf_text_host);
    tree.set_padding(perf_text_host, pad(5.0, 20.0, 5.0, 30.0));
    // lazer: DrawableProfileScore.createDrawablePerformance: OsuFont.GetFont(weight: Bold) is 16 px
    match (row.passed, row.pp) {
        (true, Some(pp)) => {
            let perf_flow = hflow_auto(tree, perf_text_host);
            anchor_origin(tree, perf_flow, Anchor::CENTRE);
            let v = osu_text(tree, perf_flow, &format_pp_number(pp), font(16.0, FontWeight::Bold, false));
            tree.set_type_name(v, "SpriteTextWithTooltip");
            anchor_origin(tree, v, Anchor::BOTTOM_LEFT);
            tree.set_colour(v, col(p.highlight1()));
            let suffix = osu_text(tree, perf_flow, "pp", font(12.0, FontWeight::Bold, false));
            tree.set_type_name(suffix, "SpriteTextWithTooltip");
            anchor_origin(tree, suffix, Anchor::BOTTOM_LEFT);
            tree.set_colour(suffix, col(p.light3()));
        }
        // shortcut: lazer distinguishes unranked / loved / processing / no-pp here; this input carries none of those fields
        _ => {
            let v = osu_text(tree, perf_text_host, "-", font(16.0, FontWeight::Bold, false));
            tree.set_type_name(v, "SpriteTextWithTooltip");
            anchor_origin(tree, v, Anchor::CENTRE);
            tree.set_colour(v, col(p.highlight1()));
        }
    }
    root
}
