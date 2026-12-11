//! The text boxes' mouse handling against the framework's `TextBox` (STRONG, read in the source; an oracle mouse script
//! would lock it): clicking in the song-select search box puts the caret at the click (the character whose centre is first
//! past the pointer, `getCharacterClosestTo`), dragging selects, a double-click selects the word and a drag after it moves
//! by words, a third click within 250 ms selects all.
//!
//! lazer: osu-framework osu.Framework/Graphics/UserInterface/TextBox.cs (`OnMouseDown`, `OnDragStart`, `OnDrag`,
//! `OnDoubleClick`, `OnMouseUp`, `getCharacterClosestTo`, `findSeparatorIndex`), MouseButtonEventManager.cs (`DoubleClickTime`).

use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use osu_ui::*;
use std::path::PathBuf;

fn sets() -> Vec<SetInfo> {
    let mut s = SetInfo::new(1, "Title", "Artist", "mapper");
    s.difficulties = vec![DifficultyInfo { name: "Hard".into(), star_rating: 3.0, ..DifficultyInfo::default() }];
    vec![s]
}

struct Rig {
    slice: SongSelectSlice,
    /// screen-space centres of the search box's characters, left to right
    centres: Vec<Vec2>,
    t: f64,
}

impl Rig {
    fn new() -> Rig {
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
        let assets = root.join(".assets/lazer");
        assert!(assets.exists(), "no .assets/lazer");
        let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, sets: sets(), select: Some((0, 0)), script: serde_json::Value::Null };
        let mut slice = SongSelectSlice::new(cfg);
        slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
        let mut rig = Rig { slice, centres: Vec::new(), t: 0.0 };
        rig.run_to(400.0);
        rig.slice.screen.type_text(&mut rig.slice.tree, "hello world");
        rig.run_to(900.0);
        rig.centres = rig.char_centres();
        assert_eq!(rig.centres.len(), 11, "one drawable per character");
        rig
    }

    fn run_to(&mut self, to: f64) {
        while self.t <= to {
            self.slice.step(self.t);
            self.t += 16.0;
        }
    }

    /// The search box's character centres in screen space, left to right.
    fn char_centres(&self) -> Vec<Vec2> {
        fn find_inner(tree: &Tree, id: NodeId) -> Option<NodeId> {
            let n = tree.node(id);
            if n.type_name == Some("InnerTextBox") {
                return Some(id);
            }
            n.children.iter().find_map(|&c| find_inner(tree, c))
        }
        fn collect(tree: &Tree, id: NodeId, out: &mut Vec<Vec2>) {
            let n = tree.node(id);
            if n.type_name == Some("FallingDownContainer") && n.parent.is_some_and(|p| tree.node(p).kind == Kind::FillFlow) {
                let q = tree.screen_space_draw_quad(id);
                out.push((q.tl + q.tr) * 0.5);
            }
            for &c in &n.children {
                collect(tree, c, out);
            }
        }
        let inner = find_inner(&self.slice.tree, self.slice.tree.root()).expect("the search box");
        let mut out = Vec::new();
        collect(&self.slice.tree, inner, &mut out);
        out.sort_by(|a, b| a.x.total_cmp(&b.x));
        out
    }

    /// Feed inputs at the current clock, then run one frame.
    fn feed(&mut self, inputs: &[Input]) {
        self.slice.input.update(&mut self.slice.tree, self.t, inputs);
        self.slice.step(self.t);
        self.t += 16.0;
    }

    fn press(&mut self, at: Vec2) {
        self.feed(&[Input::MouseMove(at), Input::MouseButton(MouseButton::Left, true)]);
    }

    fn release(&mut self) {
        self.feed(&[Input::MouseButton(MouseButton::Left, false)]);
    }

    fn type_text(&mut self, s: &str) {
        self.slice.screen.type_text(&mut self.slice.tree, s);
        // let the text container's layout tween (300 ms) settle before the next measured click
        self.run_to(self.t + 400.0);
    }

    fn text(&self) -> String {
        self.slice.screen.filter.search_text()
    }
}

#[test]
fn click_drag_and_double_click_edit_like_frameworks_text_box() {
    let mut r = Rig::new();

    // click on the second character's centre: the caret lands after it (its centre is not past the pointer)
    r.press(r.centres[1]);
    r.release();
    r.type_text("X");
    assert_eq!(r.text(), "heXllo world");

    // drag from the first character to the fourth: selects indexes 1..4, typing replaces them
    let c = r.char_centres();
    assert_eq!(c.len(), 12);
    r.press(c[0]);
    let (from, to) = (c[0], c[3]);
    for i in 1..=8 {
        let p = from + (to - from) * (i as f32 / 8.0);
        r.feed(&[Input::MouseMove(p)]);
    }
    r.release();
    r.type_text("Y");
    assert_eq!(r.text(), "hYlo world");

    // double-click in the second word selects it; typing replaces the word
    let w = r.char_centres();
    assert_eq!(w.len(), 10);
    r.press(w[5]);
    r.release();
    r.run_to(r.t + 32.0);
    r.press(w[5]);
    r.release();
    r.type_text("Z");
    assert_eq!(r.text(), "hYlo Z");

    // a third click within 250 ms of the double-click selects all
    let w = r.char_centres();
    r.press(w[1]);
    r.release();
    r.run_to(r.t + 16.0);
    r.press(w[1]);
    r.release();
    r.run_to(r.t + 16.0);
    r.press(w[0]);
    r.release();
    r.type_text("Q");
    assert_eq!(r.text(), "Q");
}
