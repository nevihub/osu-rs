//! The local profile overlay (`osu_lazer::profile_overlay`) run headless: the header values and rows in the tree with lazers
//! formats, "show more" paging (5, then lazers 50), the loading state, the graphs' vertices, row/close/tab hit-testing and a
//! 1920x1080 offscreen render that is not blank. The oracle cannot run lazer's overlay yet (no `profile` ui-tree target), so
//! these are Rust tests of the numbers and texts lazer's source gives, not oracle compares. Skips (and says so) without
//! `.assets/lazer` (the fonts).

use crate::common::root;
use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::profile_overlay::*;
use osu_lazer::results::data::ScoreRank;
use osu_lazer::results::textures::ResultsTextures;
use osu_lazer::song_select::humanize;
use osu_ui::*;

const DAY: i64 = 86_400_000;
/// 2023-11-14T22:13:20Z; the rig pins "now" three days later so the row dates read "3 days ago" etc.
const BASE: i64 = 1_700_000_000_000;
const NOW: i64 = BASE + 3 * DAY;

fn row(i: usize, title: &str) -> ProfileScoreRow {
    ProfileScoreRow {
        title: title.into(),
        artist: "Some Artist".into(),
        difficulty: "Insane".into(),
        date_ms: BASE - i as i64 * DAY,
        rank: [ScoreRank::XH, ScoreRank::X, ScoreRank::SH, ScoreRank::S, ScoreRank::A][i % 5],
        mods: if i.is_multiple_of(3) { vec!["HD".into(), "DT".into()] } else if i % 3 == 1 { vec!["HR".into()] } else { Vec::new() },
        accuracy: 0.99 - i as f64 * 0.001,
        pp: Some(1000.0 - i as f64 * 10.0),
        weight: None,
        source_label: ["osu-rs", "lazer", "stable"][i % 3].into(),
        passed: true,
    }
}

fn sample_data() -> ProfileData {
    let best: Vec<ProfileScoreRow> = (0..60).map(|i| row(i, &format!("Best Song {i}"))).collect();
    let mut recent_failed = row(0, "Recent Failed");
    recent_failed.passed = false;
    recent_failed.pp = None;
    recent_failed.rank = ScoreRank::F;
    let mut recent_pending = row(1, "Recent Pending");
    recent_pending.pp = None;
    ProfileData {
        name: "Test Player".into(),
        total_pp: 12345.6,
        accuracy: 0.987654,
        play_count: 123_456,
        maps_played: 7_890,
        best,
        best_total: None,
        recent: vec![row(0, "Recent Song"), recent_failed, recent_pending],
        pp_over_time: vec![(BASE - 2 * DAY, 100.0), (BASE - DAY, 500.0), (BASE, 12345.6)],
        plays_per_month: vec![(2026, 1, 10), (2026, 3, 30), (2026, 4, 5)],
        ranked_score: 7_890_000,
        total_score: 98_760_000,
        total_hits: 1_234_560,
        max_combo: 1_001,
        play_time_seconds: 3723,
        grade_counts: [1, 2, 3, 4, 5],
        join_date_ms: Some(BASE - 365 * DAY),
        ..Default::default()
    }
}

struct Rig {
    tree: Tree,
    input: InputManager,
    overlay: ProfileOverlay,
    /// lazers `OsuTooltipContainer` over the window, so the graphs' custom tooltips show as they would in the game
    tooltips: osu_lazer::tooltip::OsuTooltipContainer,
    t: f64,
}

fn rig(width: f32, height: f32, data: Option<ProfileData>) -> Option<Rig> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    humanize::set_now_override(Some(NOW));
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let mut input = InputManager::new();
    let r = tree.root();
    tree.set_size(r, v2(width, height));
    let mut overlay = ProfileOverlay::new(&mut tree, &mut input, r, ResultsTextures::default());
    overlay.set_data(&mut tree, &mut input, data);
    let tooltips = osu_lazer::tooltip::OsuTooltipContainer::new(&mut tree, r, None);
    let mut rig = Rig { tree, input, overlay, tooltips, t: 0.0 };
    rig.settle(300.0);
    Some(rig)
}

impl Rig {
    fn step(&mut self, inputs: &[Input]) {
        self.t += 16.0;
        self.tree.set_clock_time(ClockId(0), self.t);
        self.input.update(&mut self.tree, self.t, inputs);
        self.tooltips.update(&mut self.tree, &self.input, self.t);
        self.overlay.update(&mut self.tree, &mut self.input, self.t);
        self.tree.update();
        self.overlay.update_after_children(&mut self.tree, 16.0);
        self.tree.update();
    }

    fn settle(&mut self, ms: f64) {
        let end = self.t + ms;
        while self.t < end {
            self.step(&[]);
        }
    }

    fn show(&mut self) {
        self.overlay.show(&mut self.tree);
        self.settle(900.0);
    }

    fn texts(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut stack = vec![self.overlay.root];
        while let Some(n) = stack.pop() {
            let nd = self.tree.node(n);
            if let Some(t) = &nd.text {
                out.push(t.text.clone());
            }
            stack.extend(nd.children.iter().rev().copied());
        }
        out
    }

    fn nodes_by_type(&self, type_name: &str) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![self.overlay.root];
        while let Some(n) = stack.pop() {
            let nd = self.tree.node(n);
            if nd.type_name == Some(type_name) {
                out.push(n);
            }
            stack.extend(nd.children.iter().rev().copied());
        }
        out
    }

    fn centre(&self, n: NodeId) -> Vec2 {
        let q = self.tree.screen_space_draw_quad(n);
        v2((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0)
    }

    fn click(&mut self, at: Vec2) {
        self.step(&[Input::MouseMove(at)]);
        self.step(&[Input::MouseButton(MouseButton::Left, true)]);
        self.step(&[Input::MouseButton(MouseButton::Left, false)]);
        self.settle(50.0);
    }

    fn click_node(&mut self, n: NodeId) {
        let at = self.centre(n);
        self.click(at);
    }

    /// Moves the pointer to a screen point and lets the frame's hover land.
    fn move_to(&mut self, at: Vec2) {
        self.step(&[Input::MouseMove(at)]);
    }

    /// Every `UserGraphTooltip` node in the whole tree (the tooltip container builds it under its own root, over the overlay).
    fn graph_tooltips(&self) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![self.tree.root()];
        while let Some(n) = stack.pop() {
            let nd = self.tree.node(n);
            if nd.type_name == Some("UserGraphTooltip") {
                out.push(n);
            }
            stack.extend(nd.children.iter().rev().copied());
        }
        out
    }

    /// The texts inside the (single) custom graph tooltip the tooltip container built, in tree order.
    fn graph_tooltip_texts(&self) -> Vec<String> {
        let tips = self.graph_tooltips();
        assert_eq!(tips.len(), 1, "one UserGraphTooltip built: {tips:?}");
        let mut out = Vec::new();
        let mut stack = vec![tips[0]];
        while let Some(n) = stack.pop() {
            let nd = self.tree.node(n);
            if let Some(t) = &nd.text {
                out.push(t.text.clone());
            }
            stack.extend(nd.children.iter().rev().copied());
        }
        out
    }

    fn graph_tooltip_alpha(&self) -> f32 {
        self.graph_tooltips().first().map_or(0.0, |&n| self.tree.node(n).alpha)
    }
}

#[test]
fn the_tree_holds_the_header_values_and_the_rows_in_order() {
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    r.show();
    let texts = r.texts();
    for want in ["Test Player", "12,346", "98.76%", "123,456", "60", "3"] {
        assert!(texts.iter().any(|t| t == want), "header/section text {want:?} in {texts:?}");
    }
    // lazers full header (`ProfileHeader`): the title and info tab, the flag's country, the ranking and
    // medals/pp/play-time row with the grade counts, and ExtendedDetails' eight rows from the local figures
    for want in [
        "player info", "info", "Unknown", "Global Ranking", "-", "Country Ranking", "Medals", "Total Play Time", "1h 2m", "Ranked Score", "Hit Accuracy", "Play Count", "Total Score", "Total Hits", "Hits Per Play", "Maximum Combo", "Replays Watched by Others", "7,890,000", "98,760,000", "1,234,560", "10", "1,001", "Joined ", "one year ago", "Contributed ", "forum ", "posts", "Posted ", "comments",
    ] {
        assert!(texts.iter().any(|t| t == want), "header text {want:?} in {texts:?}");
    }
    assert!(texts.windows(2).any(|w| w[0] == "SS" && w[1] == "1") && texts.windows(2).any(|w| w[0] == "A" && w[1] == "5"), "grade counts under their badges: {texts:?}");
    // the first page is lazers initial count (5), in order, with the weighted pp and weight texts as lazer formats them:
    // row 0: pp 1000 at weight 1 -> "1,000pp" and "weighted 100%"; row 1: 990pp at 0.95.
    assert_eq!(r.overlay.visible_row_count(ProfileSectionKind::Ranks), 5);
    let title_pos: Vec<usize> = (0..5)
        .map(|i| texts.iter().position(|t| t == &format!("Best Song {i}")).unwrap_or_else(|| panic!("Best Song {i} in {texts:?}")))
        .collect();
    // the ReverseChildIDFillFlowContainer lists the later row first (it still lays out top to bottom)
    assert!(title_pos.windows(2).all(|w| w[0] > w[1]), "best rows in lazers list order (reversed child ids): {title_pos:?}");
    assert!(texts.contains(&"1,000pp".to_string()), "row 0 weighted pp: {texts:?}");
    assert!(texts.contains(&weighted_pp_text(990.0, 0.95)), "row 1 weighted pp: {texts:?}");
    assert!(texts.contains(&"weighted 100%".to_string()), "row 0 weight: {texts:?}");
    assert!(texts.contains(&"weighted 95%".to_string()), "row 1 weight: {texts:?}");
    assert!(texts.contains(&"weighted 90%".to_string()), "row 2 weight (0.95^2 = 90.25%): {texts:?}");
    // rank letter, accuracy (floored percent), date (humanised against the pinned now), mods and the osu-rs source label
    assert!(texts.contains(&"SS".to_string()), "XH shows SS: {texts:?}");
    assert!(texts.contains(&"99.00%".to_string()), "row 0 accuracy: {texts:?}");
    assert!(texts.contains(&"3 days ago".to_string()), "row 0 date: {texts:?}");
    assert!(texts.contains(&"HD".to_string()) && texts.contains(&"HR".to_string()), "mod acronyms: {texts:?}");
    assert!(texts.contains(&"osu-rs".to_string()) && texts.contains(&"lazer".to_string()) && texts.contains(&"stable".to_string()), "source labels: {texts:?}");
    // the section and subsection titles, and the play-history months (filled February reads as a column tick label too)
    for want in ["Scores", "Best Performance", "Historical", "Play History", "Recent", "Recent plays", "Jan 2026", "Apr 2026"] {
        assert!(texts.iter().any(|t| t == want), "title {want:?} in {texts:?}");
    }
    // row 0's performance panel: the pp number and its "pp" suffix as separate texts
    let perf_pos = texts.iter().position(|t| t == "Best Song 0").unwrap();
    assert!(texts[perf_pos..].contains(&"1,000".to_string()), "row 0 raw pp: {texts:?}");
}

#[test]
fn show_more_adds_lazers_page_of_fifty() {
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    r.show();
    assert_eq!(r.overlay.visible_row_count(ProfileSectionKind::Ranks), 5);
    let buttons = r.nodes_by_type("ShowMoreButton");
    assert!(!buttons.is_empty(), "a show-more button exists");
    let first = buttons[0];
    // the header is lazers full height now, so scroll the button into view first, as a player would
    for _ in 0..120 {
        let at = r.centre(first);
        if at.y > 100.0 && at.y < 1000.0 {
            break;
        }
        r.step(&[Input::MouseMove(v2(960.0, 500.0)), Input::Scroll { delta: v2(0.0, -5.0), precise: false }]);
    }
    r.settle(600.0);
    r.click_node(first);
    r.settle(200.0);
    assert_eq!(r.overlay.visible_row_count(ProfileSectionKind::Ranks), 55, "5 + lazers page of 50");
    assert!(r.overlay.row_node(ProfileSectionKind::Ranks, 54).is_some());
    assert!(r.overlay.row_node(ProfileSectionKind::Ranks, 55).is_none());
    // one more page takes the rest and the button hides (alpha 0); scroll it back into view first, as a player would
    for _ in 0..120 {
        let at = r.centre(first);
        if at.y > 100.0 && at.y < 1000.0 {
            break;
        }
        r.step(&[Input::MouseMove(v2(960.0, 500.0)), Input::Scroll { delta: v2(0.0, -5.0), precise: false }]);
    }
    r.settle(600.0);
    r.click_node(first);
    r.settle(200.0);
    assert_eq!(r.overlay.visible_row_count(ProfileSectionKind::Ranks), 60);
    assert_eq!(r.tree.node(first).alpha, 0.0, "no more pages: the button is gone");
}

#[test]
fn no_data_shows_the_loading_state_until_data_lands() {
    let Some(mut r) = rig(1920.0, 1080.0, None) else { return };
    r.show();
    let texts = r.texts();
    assert!(texts.contains(&"Loading...".to_string()), "loading line: {texts:?}");
    assert!(!texts.contains(&"Test Player".to_string()));
    let layers = r.nodes_by_type("LoadingLayer");
    assert_eq!(layers.len(), 1);
    assert!(r.tree.node(layers[0]).alpha > 0.9, "the loading layer covers: {}", r.tree.node(layers[0]).alpha);
    r.overlay.set_data(&mut r.tree, &mut r.input, Some(sample_data()));
    r.settle(400.0);
    assert!(r.tree.node(layers[0]).alpha < 0.1, "the loading layer faded out: {}", r.tree.node(layers[0]).alpha);
    assert!(r.texts().contains(&"Test Player".to_string()));
}

#[test]
fn the_graphs_vertices_follow_the_hand_made_series() {
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    r.show();
    r.settle(400.0);
    // pp over time: 100, 500, 12345.6 -> descending y (the largest total at the top), x increasing
    let verts = r.overlay.pp_graph_vertices(&r.tree);
    assert_eq!(verts.len(), 3, "one vertex per pp point: {verts:?}");
    assert!(verts[2].y < verts[1].y && verts[1].y < verts[0].y, "pp rises: {verts:?}");
    assert_eq!(verts[2].y, 0.0, "the maximum sits at the top (radius accounted): {verts:?}");
    assert!(verts[0].x < verts[1].x && verts[1].x < verts[2].x, "time runs left to right: {verts:?}");
    // play history with the filled February: 10, 0, 30, 5 -> the 30 touches the top, the 0 the bottom
    let hist = r.overlay.history_graph_vertices(&r.tree);
    assert_eq!(hist.len(), 4, "January..April with February filled in: {hist:?}");
    assert_eq!(hist[2].y, 0.0, "the fullest month at the top: {hist:?}");
    assert!(hist[1].y > hist[0].y && hist[1].y > hist[3].y && hist[1].y > hist[2].y, "the empty month at the bottom: {hist:?}");
    // both graphs draw through a `SmoothPath` (lazers `LineGraph.path`) holding exactly those vertices, radius 1,
    // with no box segments or dots left in the tree
    assert!(r.nodes_by_type("LineSegment").is_empty() && r.nodes_by_type("LineDot").is_empty(), "no box line remains");
    let smooths = r.nodes_by_type("SmoothPath");
    assert_eq!(smooths.len(), 2, "one SmoothPath per graph: {smooths:?}");
    for n in &smooths {
        let st = r.tree.path(*n).expect("path state");
        assert_eq!(st.path_radius, 1.0, "LineGraph PathRadius");
        assert!(st.vertices.iter().zip(st.full.as_deref().expect("full polyline")).all(|(a, b)| a == b), "full == vertices");
    }
    let stored: Vec<Vec<Vec2>> = smooths.iter().map(|&n| r.tree.path(n).expect("path state").vertices.clone()).collect();
    for want in [r.overlay.pp_graph_vertices(&r.tree), r.overlay.history_graph_vertices(&r.tree)] {
        assert!(
            stored.iter().any(|got| got.len() == want.len() && got.iter().zip(&want).all(|(a, b)| (a.x - b.x).abs() < 0.05 && (a.y - b.y).abs() < 0.05)),
            "a SmoothPath holds {want:?}: {stored:?}"
        );
    }
    // the row ticks run 0, then by lazers interval (range 30 over 6 ticks -> exact 6 -> multiplier 5 at base 1 -> every 5,
    // skipping those below the minimum 0): labels 0, 5, 10, 15, 20, 25, 30
    let texts = r.texts();
    for want in ["0", "10", "30"] {
        assert!(texts.contains(&want.to_string()), "row tick {want:?}: {texts:?}");
    }
}

#[test]
fn a_row_click_and_the_close_button_report_their_events() {
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    r.show();
    assert!(r.overlay.is_shown());
    let first = r.overlay.row_node(ProfileSectionKind::Ranks, 0).expect("best row 0");
    r.click_node(first);
    assert_eq!(r.overlay.take_events(), vec![ProfileEvent::RowClicked { section: ProfileSectionKind::Ranks, index: 0 }]);
    // the third tab (Recent) scrolls the recent plays under the tab bar; their first row then reports itself
    let tabs = r.nodes_by_type("ProfileSectionTabItem");
    assert_eq!(tabs.len(), 3);
    r.click_node(tabs[2]);
    r.settle(2500.0);
    let recent0 = r.overlay.row_node(ProfileSectionKind::Recent, 0).expect("recent row 0");
    let at = r.centre(recent0);
    assert!(at.y > 40.0 && at.y < 1080.0, "the recent row scrolled into view at {at:?}");
    r.click_node(recent0);
    assert_eq!(r.overlay.take_events(), vec![ProfileEvent::RowClicked { section: ProfileSectionKind::Recent, index: 0 }]);
    // close hides the overlay and reports Close
    r.click_node(r.overlay.close_node());
    assert_eq!(r.overlay.take_events(), vec![ProfileEvent::Close]);
    assert!(!r.overlay.is_shown(), "close hid the overlay");
    r.settle(700.0);
    assert!(!r.overlay.is_visible(&r.tree), "and it faded away");
}

#[test]
fn the_overlay_renders_at_1920x1080_and_is_not_blank() {
    use osu_render::{RenderConfig, Renderer, Scene};
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    r.show();
    let _one_at_a_time = crate::pixel_lock();
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, cfg)) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut scene = Scene::new();
    let mut emitter = Emitter::new();
    emitter.emit(&r.tree, &mut scene, EmitOptions::default());
    renderer.render(&scene).expect("render");
    let img = renderer.read_pixels().expect("pixels");
    assert_eq!((img.width(), img.height()), (1920, 1080));
    let mut covered = 0u64;
    let mut bright = 0u64;
    for p in img.pixels() {
        let sum = u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
        if sum > 30 {
            covered += 1;
        }
        if sum > 300 {
            bright += 1;
        }
    }
    // the overlay covers the middle 85% of the window; its panels, graphs and text are far from blank
    assert!(covered > 500_000, "covered pixels: {covered}");
    assert!(bright > 1_000, "bright (text/graph) pixels: {bright}");
}

#[test]
fn hovering_a_graph_snaps_the_ball_to_the_nearest_point_and_shows_its_tooltip() {
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    r.show();
    r.settle(1600.0); // the reveal (1500 ms) is done
    // the pp graph: 100, 500, 12,345.6 pp on 2023-11-12/13/14 -> "November 2023" for all three
    let area = r.overlay.pp_graph_area();
    let want_counts = ["100", "500", "12,346"];
    for i in 0..3usize {
        let q = r.tree.screen_space_draw_quad(area);
        let w = q.br.x - q.tl.x;
        let h = q.br.y - q.tl.y;
        // the last point's exact right edge is outside the area's hit test, so aim 2 px inside it (still rounds to it)
        let local_x = if i == 2 { w - 2.0 } else { w * i as f32 / 2.0 };
        r.move_to(v2(q.tl.x + local_x, q.tl.y + h / 2.0));
        r.settle(600.0);
        assert_eq!(r.overlay.pp_graph_hovered_index(), Some(i), "hovered point {i}");
        let want = UserGraphTooltipContent { name: "pp".into(), count: want_counts[i].into(), time: "November 2023".into() };
        assert_eq!(r.overlay.pp_graph_tooltip_content(), Some(want.clone()), "tooltip content {i}");
        // the ball (200 ms move, settled) sits on the vertex; lazer's ball y is the fraction of the full height, the
        // vertex's is of height - 2 (the path radius), at most 2 px apart here
        let verts = r.overlay.pp_graph_vertices(&r.tree);
        let ball_at = r.centre(r.overlay.pp_graph_ball_node());
        let want_at = v2(q.tl.x + verts[i].x, q.tl.y + verts[i].y);
        assert!((ball_at.x - want_at.x).abs() < 4.0 && (ball_at.y - want_at.y).abs() < 4.0, "ball at {ball_at:?} for vertex {want_at:?} (point {i})");
        let bar = r.overlay.pp_graph_bar_node();
        assert!(r.tree.node(bar).alpha > 0.9, "bar shown: {}", r.tree.node(bar).alpha);
        // the custom tooltip the container built shows that point's label, count and month
        assert_eq!(r.tooltips.displayed(), Some(area), "tooltip displayed for point {i}");
        assert!(r.graph_tooltip_alpha() > 0.9, "tooltip faded in: {}", r.graph_tooltip_alpha());
        assert_eq!(r.graph_tooltip_texts(), vec![want.name.clone(), want.count.clone(), want.time.clone()], "tooltip texts {i}");
    }
    // leaving the graph hides the bar and the tooltip
    r.move_to(v2(20.0, 20.0));
    r.settle(600.0);
    let bar = r.overlay.pp_graph_bar_node();
    assert!(r.tree.node(bar).alpha < 0.1, "bar hidden after leaving: {}", r.tree.node(bar).alpha);
    assert_eq!(r.tooltips.displayed(), None, "tooltip no longer displayed");
    assert!(r.graph_tooltip_alpha() < 0.1, "tooltip faded out: {}", r.graph_tooltip_alpha());

    // the play-history graph: scroll the Historical section in, hover its fullest month (March 2026, 30 plays; February filled)
    let tabs = r.nodes_by_type("ProfileSectionTabItem");
    r.click_node(tabs[1]);
    r.settle(2500.0);
    let harea = r.overlay.history_graph_area();
    let q = r.tree.screen_space_draw_quad(harea);
    let (w, h) = (q.br.x - q.tl.x, q.br.y - q.tl.y);
    assert!(q.tl.y > 0.0 && q.tl.y < 1080.0 && w > 100.0, "history graph on screen at {q:?}");
    r.move_to(v2(q.tl.x + w * 2.0 / 3.0, q.tl.y + h / 2.0));
    r.settle(600.0);
    assert_eq!(r.overlay.history_graph_hovered_index(), Some(2), "March is the third filled month");
    let want = UserGraphTooltipContent { name: "plays".into(), count: "30".into(), time: "March 2026".into() };
    assert_eq!(r.overlay.history_graph_tooltip_content(), Some(want.clone()));
    assert_eq!(r.tooltips.displayed(), Some(harea));
    assert_eq!(r.graph_tooltip_texts(), vec![want.name, want.count, want.time]);
    let hbar = r.overlay.history_graph_bar_node();
    assert!(r.tree.node(hbar).alpha > 0.9, "history bar shown: {}", r.tree.node(hbar).alpha);
    r.move_to(v2(20.0, 20.0));
    r.settle(600.0);
    assert!(r.tree.node(hbar).alpha < 0.1, "history bar hidden after leaving: {}", r.tree.node(hbar).alpha);
    assert!(r.graph_tooltip_alpha() < 0.1, "history tooltip faded out: {}", r.graph_tooltip_alpha());
}

#[test]
fn the_waves_sweep_up_on_show_and_down_on_hide() {
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    let waves = r.overlay.wave_nodes().to_vec();
    assert_eq!(waves.len(), 4, "four waves");
    let finals: Vec<f32> = waves.iter().map(|&(_, y)| y).collect();
    assert_eq!(finals, vec![-930.0, -560.0, -390.0, -220.0], "WaveContainer FinalPositions");
    let rotations: Vec<f32> = waves.iter().map(|&(n, _)| r.tree.node(n).rotation).collect();
    assert_eq!(rotations, vec![13.0, -7.0, 4.0, -2.0], "wave rotations");
    // hidden at build: every wave still at the top (Y 0), height 1.5x the window's (Wave.Update)
    for &(n, _) in &waves {
        assert_eq!(r.tree.node(n).position.y, 0.0, "wave starts at the top");
    }
    assert!((r.tree.draw_size(waves[0].0).y - 1620.0).abs() < 1.0, "wave height: {}", r.tree.draw_size(waves[0].0).y);
    // PopIn: the waves sweep up to their finals over 800 ms (show() settles 900), and the waves container then covers
    // nothing (the content is fully up: UpdateAfterChildren's height is 0)
    r.show();
    for &(n, final_y) in &waves {
        let y = r.tree.node(n).position.y;
        assert!((y - final_y).abs() < 0.5, "wave swept to {final_y}: at {y}");
    }
    let container_h = r.tree.draw_size(r.overlay.waves_container_node()).y;
    assert!(container_h < 1.0, "waves container masked away at rest: {container_h}");
    // PopOut: the waves sweep down to the overlay height over 500 ms
    r.overlay.hide(&mut r.tree);
    r.settle(1600.0);
    // (within a frame of the bottom: the root's own 500 ms fade-out makes the subtree not present in this tree, which
    // stops the waves' transforms on their last frame, 1054.7 — invisible either way, the overlay has faded out)
    for &(n, _) in &waves {
        let y = r.tree.node(n).position.y;
        assert!((y - 1080.0).abs() < 40.0, "wave swept down to the bottom: at {y}");
    }
}

#[test]
fn the_pp_graph_line_is_drawn_between_its_vertices() {
    use osu_render::{RenderConfig, Renderer, Scene};
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    r.show();
    r.settle(2000.0); // past the 1500 ms reveal, so the masked line is fully out
    let _one_at_a_time = crate::pixel_lock();
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, cfg)) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut scene = Scene::new();
    let mut emitter = Emitter::new();
    emitter.emit(&r.tree, &mut scene, EmitOptions::default());
    renderer.render(&scene).expect("render");
    let img = renderer.read_pixels().expect("pixels");
    // keep the picture for looking at (the brief's `$CARGO_TARGET_DIR/pictures/`, a temp folder otherwise)
    let dir = std::env::var_os("CARGO_TARGET_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("osu-rs-profile-graphs"));
    std::fs::create_dir_all(dir.join("pictures")).expect("picture dir");
    img.save(dir.join("pictures/profile-graphs.png")).expect("save picture");

    let area = r.overlay.pp_graph_area();
    let q = r.tree.screen_space_draw_quad(area);
    let verts = r.overlay.pp_graph_vertices(&r.tree);
    assert_eq!(verts.len(), 3, "pp vertices: {verts:?}");
    // yellow like `OsuColour.Yellow` (ffcc22) blended over the header: red and green well above blue
    let yellowish = |p: &[u8; 4]| u32::from(p[0]) > 90 && u32::from(p[1]) > 60 && u32::from(p[0]) > u32::from(p[2]) + 40 && u32::from(p[1]) > u32::from(p[2]) + 20;
    let mut sampled = 0usize;
    for pair in verts.windows(2) {
        for t in [0.25f32, 0.5, 0.75] {
            let local = pair[0] + (pair[1] - pair[0]) * t;
            let (cx, cy) = ((q.tl.x + local.x).round() as i32, (q.tl.y + local.y).round() as i32);
            let mut found: Option<[u8; 4]> = None;
            for dy in -3..=3 {
                for dx in -3..=3 {
                    let (x, y) = (cx + dx, cy + dy);
                    if x < 0 || y < 0 || x >= img.width() as i32 || y >= img.height() as i32 {
                        continue;
                    }
                    let p = img.get_pixel(x as u32, y as u32).0;
                    if yellowish(&p) {
                        found = Some(p);
                    }
                }
            }
            assert!(found.is_some(), "line pixel between vertices at ({cx}, {cy}) (t={t}): neighbourhood best missing");
            sampled += 1;
        }
    }
    assert_eq!(sampled, 6, "three between-vertex samples per segment, both segments");
}

/// A 1920x1080 picture of the full header with the pictures loaded (as the app loads them), saved beside the
/// pp-graph picture (or to `OSU_RS_PROFILE_PNG` when set); also not blank.
#[test]
fn the_header_renders_at_1920x1080() {
    use osu_render::{RenderConfig, Renderer, Scene};
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    humanize::set_now_override(Some(NOW));
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let r = tree.root();
    tree.set_size(r, v2(1920.0, 1080.0));
    let mut input = InputManager::new();
    let mut overlay = ProfileOverlay::new(&mut tree, &mut input, r, ResultsTextures::load(&assets));
    overlay.set_data(&mut tree, &mut input, Some(sample_data()));
    let _tooltips = osu_lazer::tooltip::OsuTooltipContainer::new(&mut tree, r, None);
    let mut t = 0.0;
    let step = |tree: &mut Tree, input: &mut InputManager, overlay: &mut ProfileOverlay, t: &mut f64| {
        *t += 16.0;
        tree.set_clock_time(ClockId(0), *t);
        input.update(tree, *t, &[]);
        overlay.update(tree, input, *t);
        tree.update();
        overlay.update_after_children(tree, 16.0);
        tree.update();
    };
    overlay.show(&mut tree);
    for _ in 0..250 {
        step(&mut tree, &mut input, &mut overlay, &mut t);
    }
    let _one_at_a_time = crate::pixel_lock();
    let cfg = RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() };
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, cfg)) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut scene = Scene::new();
    Emitter::new().emit(&tree, &mut scene, EmitOptions::default());
    renderer.render(&scene).expect("render");
    let img = renderer.read_pixels().expect("pixels");
    let path = std::env::var_os("OSU_RS_PROFILE_PNG").map(std::path::PathBuf::from).unwrap_or_else(|| {
        let dir = std::env::var_os("CARGO_TARGET_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("osu-rs-profile-header"));
        dir.join("pictures/profile-header.png")
    });
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("picture dir");
    }
    img.save(&path).expect("save picture");
    // not blank: the header's pink-tinted panels and white text leave many non-background pixels
    let non_bg = img.pixels().filter(|p| p.0[0] > 12 || p.0[1] > 12 || p.0[2] > 12).count();
    assert!(non_bg > 100_000, "header picture is not blank ({non_bg} lit pixels)");
}

/// Descendants of `root` (including `root`) with the given dump type, in tree order.
fn descendants(tree: &Tree, root: NodeId, type_name: &str) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack = vec![root];
    while let Some(n) = stack.pop() {
        let nd = tree.node(n);
        if nd.type_name == Some(type_name) {
            out.push(n);
        }
        stack.extend(nd.children.iter().rev().copied());
    }
    out
}

/// Lazer's `ShowMoreButton`: a `ChevronIcon` (7.5 px) on each side of the text, spacing 10, margins
/// horizontal 20 / vertical 5, `Foreground1` at rest and `Light1` on hover (200 ms fades), and the pill's
/// corner radius stays at half its 22 px height (11).
#[test]
fn show_more_button_has_lazers_chevrons_and_the_pill_radius() {
    use osu_lazer::song_select::theme::OverlayColourProvider;
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    r.show();
    let p = OverlayColourProvider { hue: 333 };
    let close = |a: [f32; 4], b: Color4| a.iter().zip(b.to_array()).all(|(x, y)| (x - y).abs() <= 1.0 / 255.0 + 1e-6);
    let buttons = descendants(&r.tree, r.overlay.root, "ShowMoreButton");
    assert_eq!(buttons.len(), 2, "best and recent show-more buttons");
    for &button in &buttons {
        let chevrons = descendants(&r.tree, button, "ChevronIcon");
        assert_eq!(chevrons.len(), 2, "a chevron on each side of the text");
        for &c in &chevrons {
            assert_eq!(r.tree.node(c).size, v2(7.5, 7.5), "ChevronIcon size");
            let idle = r.tree.node(c).colour.tl.to_vector();
            assert!(close(idle, p.foreground1()), "idle chevron colour {idle:?} is Foreground1 {:?}", p.foreground1());
        }
        let pill = r.tree.node(r.tree.node(button).children[1]).children[0];
        assert_eq!(r.tree.node(pill).type_name, Some("CircularContainer"));
        assert_eq!(r.tree.node(pill).corner_radius, 11.0, "half the pill's 22 px height");
        let text_container = r.tree.node(pill).children[1];
        assert_eq!(r.tree.node(text_container).spacing, v2(10.0, 10.0), "textContainer spacing");
        assert_eq!(r.tree.node(text_container).margin, MarginPadding { top: 5.0, right: 20.0, bottom: 5.0, left: 20.0 }, "textContainer margin");
        // left chevron, text, right chevron in that order
        let kinds: Vec<&str> = r.tree.node(text_container).children.iter().map(|&c| r.tree.node(c).type_name.unwrap_or("?")).collect();
        assert_eq!(kinds, ["ChevronIcon", "OsuSpriteText", "ChevronIcon"], "chevrons flank the text: {kinds:?}");
    }
    // hover: both chevrons fade to Light1 over 200 ms; leaving restores Foreground1
    let first = buttons[0];
    let chevrons = descendants(&r.tree, first, "ChevronIcon");
    // lazers full header pushes the button below the fold: scroll it into view first
    for _ in 0..120 {
        let at = r.centre(first);
        if at.y > 100.0 && at.y < 1000.0 {
            break;
        }
        r.step(&[Input::MouseMove(v2(960.0, 500.0)), Input::Scroll { delta: v2(0.0, -5.0), precise: false }]);
    }
    r.settle(600.0);
    r.move_to(r.centre(first));
    r.settle(300.0);
    for &c in &chevrons {
        let got = r.tree.node(c).colour.tl.to_vector();
        assert!(close(got, p.light1()), "hovered chevron colour {got:?} is Light1 {:?}", p.light1());
    }
    r.move_to(v2(20.0, 20.0));
    r.settle(300.0);
    for &c in &chevrons {
        let got = r.tree.node(c).colour.tl.to_vector();
        assert!(close(got, p.foreground1()), "restored chevron colour {got:?} is Foreground1 {:?}", p.foreground1());
    }
}
