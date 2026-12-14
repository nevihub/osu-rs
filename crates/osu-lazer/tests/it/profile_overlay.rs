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
        recent: vec![row(0, "Recent Song"), recent_failed, recent_pending],
        pp_over_time: vec![(BASE - 2 * DAY, 100.0), (BASE - DAY, 500.0), (BASE, 12345.6)],
        plays_per_month: vec![(2026, 1, 10), (2026, 3, 30), (2026, 4, 5)],
    }
}

struct Rig {
    tree: Tree,
    input: InputManager,
    overlay: ProfileOverlay,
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
    let mut rig = Rig { tree, input, overlay, t: 0.0 };
    rig.settle(300.0);
    Some(rig)
}

impl Rig {
    fn step(&mut self, inputs: &[Input]) {
        self.t += 16.0;
        self.tree.set_clock_time(ClockId(0), self.t);
        self.input.update(&mut self.tree, self.t, inputs);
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
}

#[test]
fn the_tree_holds_the_header_values_and_the_rows_in_order() {
    let Some(mut r) = rig(1920.0, 1080.0, Some(sample_data())) else { return };
    r.show();
    let texts = r.texts();
    for want in ["Test Player", "12,346", "98.76%", "123,456", "7,890", "60", "3"] {
        assert!(texts.iter().any(|t| t == want), "header/section text {want:?} in {texts:?}");
    }
    // the first page is lazers initial count (5), in order, with the weighted pp and weight texts as lazer formats them:
    // row 0: pp 1000 at weight 1 -> "1,000pp" and "100% weight"; row 1: 990pp at 0.95.
    assert_eq!(r.overlay.visible_row_count(ProfileSectionKind::Ranks), 5);
    let title_pos: Vec<usize> = (0..5)
        .map(|i| texts.iter().position(|t| t == &format!("Best Song {i}")).unwrap_or_else(|| panic!("Best Song {i} in {texts:?}")))
        .collect();
    assert!(title_pos.windows(2).all(|w| w[0] < w[1]), "best rows in order: {title_pos:?}");
    assert!(texts.contains(&"1,000pp".to_string()), "row 0 weighted pp: {texts:?}");
    assert!(texts.contains(&weighted_pp_text(990.0, 0.95)), "row 1 weighted pp: {texts:?}");
    assert!(texts.contains(&"100% weight".to_string()), "row 0 weight: {texts:?}");
    assert!(texts.contains(&"95% weight".to_string()), "row 1 weight: {texts:?}");
    assert!(texts.contains(&"90% weight".to_string()), "row 2 weight (0.95^2 = 90.25%): {texts:?}");
    // rank letter, accuracy (floored percent), date (humanised against the pinned now), mods and the osu-rs source label
    assert!(texts.contains(&"SS".to_string()), "XH shows SS: {texts:?}");
    assert!(texts.contains(&"99.00%".to_string()), "row 0 accuracy: {texts:?}");
    assert!(texts.contains(&"3 days ago".to_string()), "row 0 date: {texts:?}");
    assert!(texts.contains(&"HD".to_string()) && texts.contains(&"HR".to_string()), "mod acronyms: {texts:?}");
    assert!(texts.contains(&"osu-rs".to_string()) && texts.contains(&"lazer".to_string()) && texts.contains(&"stable".to_string()), "source labels: {texts:?}");
    // the section and subsection titles, and the play-history months (filled February reads as a column tick label too)
    for want in ["Top ranks", "Best performance", "Historical", "Play history", "Recent", "Recent plays", "Jan 2026", "Apr 2026"] {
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
