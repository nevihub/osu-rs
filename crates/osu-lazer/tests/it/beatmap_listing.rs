//! The beatmap listing overlay (`osu_lazer::beatmap_listing`) run headless: the card grid's layout, the search and paging events, the
//! download button and the card states. The oracle cannot run lazer's real overlay (it needs the online API), so these are Rust tests of
//! the layout numbers lazer's source gives (`BeatmapCard.WIDTH` 345, `HEIGHT` 80, grid `Spacing` 10, `Padding` 20), not oracle compares.
//! Skips (and says so) without `.assets/lazer` (the fonts).

use crate::common::root;
use osu_lazer::beatmap_listing::*;
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::song_select::host::scaling_content;
use osu_ui::*;

struct Rig {
    tree: Tree,
    input: InputManager,
    overlay: BeatmapListingOverlay,
    t: f64,
}

fn rig() -> Option<Rig> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let mut input = InputManager::new();
    let r = tree.root();
    tree.set_size(r, v2(1366.0, 768.0));
    let content = scaling_content(&mut tree, r);
    let overlay = BeatmapListingOverlay::new(&mut tree, &mut input, content, ListingGlyphs::default(), LastHoverPlayback::default());
    let mut rig = Rig { tree, input, overlay, t: 0.0 };
    rig.overlay.show(&mut rig.tree);
    rig.run(600.0);
    Some(rig)
}

impl Rig {
    fn step(&mut self, inputs: &[Input]) {
        self.t += 16.0;
        self.tree.set_clock_time(ClockId(0), self.t);
        self.input.update(&mut self.tree, self.t, inputs);
        self.overlay.update(&mut self.tree, self.t);
        self.tree.update();
        self.overlay.update_after_children(&mut self.tree, 16.0);
        self.tree.update();
    }

    fn run(&mut self, ms: f64) {
        let end = self.t + ms;
        while self.t < end {
            self.step(&[]);
        }
    }

    fn page(&mut self, ids: std::ops::Range<u64>, first: bool, more: bool) {
        let cards: Vec<ListingCard> = ids.map(card).collect();
        self.overlay.set_page(&mut self.tree, &mut self.input, &cards, first, more);
        self.run(100.0);
    }

    fn pos(&self, id: u64) -> Vec2 {
        let n = self.overlay.card_node(id).expect("card");
        self.tree.to_screen_space(n, v2(0.0, 0.0))
    }

    fn click(&mut self, at: Vec2) {
        self.step(&[Input::MouseMove(at)]);
        self.step(&[Input::MouseButton(MouseButton::Left, true)]);
        self.step(&[Input::MouseButton(MouseButton::Left, false)]);
    }
}

fn card(id: u64) -> ListingCard {
    ListingCard {
        id,
        title: format!("Song {id}"),
        artist: "Some Artist".into(),
        creator: "Mapper".into(),
        status: "ranked".into(),
        play_count: 1_234_567,
        favourites: 89,
        date: "2026-11-18".into(),
        stars: vec![1.5, 3.2, 5.8],
    }
}

#[test]
fn cards_are_345_by_80_in_rows_of_three_at_1366_wide() {
    let Some(mut r) = rig() else { return };
    r.page(1..13, true, true);
    assert_eq!(r.overlay.card_count(), 12);
    let n = r.overlay.card_node(1).unwrap();
    assert_eq!(r.tree.draw_size(n), v2(345.0, 80.0));
    // 1366 wide, 20 padding each side: 1326 for the grid; three cards and two gaps of 10 are 1055, four would be 1420
    let ps: Vec<Vec2> = (1..=12).map(|i| r.pos(i)).collect();
    let rows: Vec<f32> = ps.iter().map(|p| p.y).collect();
    assert!((rows[1] - rows[0]).abs() < 0.01 && (rows[2] - rows[0]).abs() < 0.01, "three on the first row: {rows:?}");
    assert!(rows[3] > rows[0], "the fourth wraps: {rows:?}");
    assert!((rows[3] - rows[0] - 90.0).abs() < 0.01, "a row is the card's 80 plus the spacing 10: {rows:?}");
    assert!((ps[1].x - ps[0].x - 355.0).abs() < 0.01, "the next card is 345 + 10 to the right: {ps:?}");
    // a row of three is centred in the 1326 of the grid (the cards are anchored TopCentre)
    let left_gap = ps[0].x - 20.0;
    let right_gap = 1366.0 - 20.0 - (ps[2].x + 345.0);
    assert!((left_gap - right_gap).abs() < 1.0, "centred: {left_gap} vs {right_gap}");
}

#[test]
fn the_first_open_asks_for_a_search_and_typing_asks_again_after_the_delay() {
    let Some(mut r) = rig() else { return };
    assert_eq!(r.overlay.take_events(), vec![ListingEvent::Search { text: String::new(), status: 0 }]);
    r.overlay.type_text(&mut r.tree, "free");
    r.run(100.0);
    assert!(r.overlay.take_events().is_empty(), "not before the typing delay");
    r.overlay.type_text(&mut r.tree, "dom");
    r.run(400.0);
    assert_eq!(r.overlay.take_events(), vec![ListingEvent::Search { text: "freedom".into(), status: 0 }]);
    r.overlay.backspace(&mut r.tree);
    r.run(400.0);
    assert_eq!(r.overlay.take_events(), vec![ListingEvent::Search { text: "freedo".into(), status: 0 }]);
}

#[test]
fn the_next_page_is_asked_for_near_the_end_and_adds_cards_without_repeats() {
    let Some(mut r) = rig() else { return };
    let _ = r.overlay.take_events();
    r.page(1..91, true, true);
    r.overlay.set_loading(&mut r.tree, false);
    r.run(700.0);
    // at the top of a long list: nothing asked
    assert!(!r.overlay.take_events().contains(&ListingEvent::NextPage));
    // scroll to the end with the wheel
    for _ in 0..150 {
        r.step(&[Input::MouseMove(v2(600.0, 400.0)), Input::Scroll { delta: v2(0.0, -3.0), precise: false }]);
    }
    r.run(1500.0);
    let ev = r.overlay.take_events();
    assert!(ev.contains(&ListingEvent::NextPage), "{ev:?}");
    // the page overlaps the first one by five sets: lazer leaves the repeats out
    r.page(86..116, false, false);
    assert_eq!(r.overlay.card_count(), 115);
    // a search replaces them
    r.page(100..103, true, false);
    assert_eq!(r.overlay.card_ids(), vec![100, 101, 102]);
}

#[test]
fn a_page_with_nothing_shows_the_not_found_line() {
    let Some(mut r) = rig() else { return };
    r.page(0..0, true, false);
    assert_eq!(r.overlay.card_count(), 0);
    let msg = r.tree.node(r.tree.root()).children.len();
    assert!(msg > 0);
}

#[test]
fn the_download_button_downloads_and_the_card_follows_the_download() {
    let Some(mut r) = rig() else { return };
    let _ = r.overlay.take_events();
    r.page(1..4, true, false);
    let p = r.pos(1);
    // over the card the button shows (its column is the card's right edge)
    let on_button = v2(p.x + 345.0 - 13.0, p.y + 40.0);
    r.step(&[Input::MouseMove(on_button)]);
    r.run(500.0);
    r.click(on_button);
    assert_eq!(r.overlay.take_events(), vec![ListingEvent::Download(1)]);
    r.overlay.set_card_state(&mut r.tree, 1, CardState::Downloading(0.4));
    r.run(500.0);
    assert_eq!(r.overlay.card_state(1), Some(CardState::Downloading(0.4)));
    // while it downloads the button does nothing
    r.click(on_button);
    assert!(r.overlay.take_events().is_empty());
    r.overlay.set_card_state(&mut r.tree, 1, CardState::Importing);
    r.run(500.0);
    r.overlay.set_card_state(&mut r.tree, 1, CardState::Done);
    r.run(500.0);
    r.step(&[Input::MouseMove(on_button)]);
    r.run(500.0);
    r.click(on_button);
    assert_eq!(r.overlay.take_events(), vec![ListingEvent::Present(1)]);
    // a failed download can be tried again
    r.overlay.set_card_state(&mut r.tree, 2, CardState::Failed("the download was cut off".into()));
    r.run(500.0);
    let q = r.pos(2);
    let on2 = v2(q.x + 345.0 - 13.0, q.y + 40.0);
    r.step(&[Input::MouseMove(on2)]);
    r.run(500.0);
    r.click(on2);
    assert_eq!(r.overlay.take_events(), vec![ListingEvent::Download(2)]);
}

#[test]
fn a_status_tab_searches_at_once_and_covers_land_on_their_card() {
    let Some(mut r) = rig() else { return };
    let _ = r.overlay.take_events();
    r.page(1..3, true, false);
    r.overlay.set_status(&mut r.tree, 1);
    assert_eq!(r.overlay.status(), 1);
    assert_eq!(r.overlay.cards_without_cover(), vec![1, 2]);
    let tex = Texture::from_rgba("test-cover", "test", vec![255; 4 * 4 * 4], 4, 4, 1.0);
    if let Some(t) = tex {
        r.overlay.set_cover(&mut r.tree, 2, t);
        assert_eq!(r.overlay.cards_without_cover(), vec![1]);
    }
}

/// The screen-space quads `[tl.x, tl.y, tr.x, ...]` of the caret and of each typed character under the box of type `box_type`, from a dump.
fn caret_and_glyphs(lines: &[String], box_type: &str) -> (Option<f64>, Vec<(f64, f64)>) {
    let nodes: Vec<serde_json::Value> = lines.iter().map(|l| serde_json::from_str(l).unwrap()).collect();
    let Some(path) = nodes.iter().find(|n| n["type"] == box_type).and_then(|n| n["path"].as_str()) else { return (None, Vec::new()) };
    let prefix = format!("{path}.");
    let under = || nodes.iter().filter(|n| n["path"].as_str().is_some_and(|p| p.starts_with(&prefix)));
    // the caret's centre: its left edge plus half its width
    let caret = under().find(|n| n["type"] == "OsuCaret").map(|c| (c["quad"][0].as_f64().unwrap() + c["quad"][2].as_f64().unwrap()) / 2.0);
    // each character's left and right edge
    let glyphs = under().filter(|n| n["type"] == "FallingDownContainer").map(|g| (g["quad"][0].as_f64().unwrap(), g["quad"][2].as_f64().unwrap())).collect();
    (caret, glyphs)
}

/// Typing in the listing's search box moves the caret to the right edge of the typed text.
#[test]
fn the_search_caret_follows_the_typed_text() {
    let Some(mut r) = rig() else { return };
    let dump = |r: &mut Rig| {
        r.tree.read_all();
        let state = |id: NodeId| (r.tree.node(id).load_state.name(), r.tree.node(id).is_alive);
        let mut lines = Vec::new();
        osu_ui::dump::dump_node(&r.tree, r.overlay.root, &state, &mut lines);
        lines
    };
    let (caret0, _) = caret_and_glyphs(&dump(&mut r), "BeatmapSearchTextBox");
    let caret0 = caret0.expect("caret");
    r.overlay.type_text(&mut r.tree, "free");
    r.run(400.0);
    let (caret, glyphs) = caret_and_glyphs(&dump(&mut r), "BeatmapSearchTextBox");
    assert_eq!(glyphs.len(), 4);
    let last_right = glyphs.last().unwrap().1;
    assert!(caret.unwrap() > caret0 + 5.0, "caret moved right of the start");
    assert!((caret.unwrap() - last_right).abs() < 1.0, "caret {caret:?} stands at the last glyph's right edge {last_right}");
}
