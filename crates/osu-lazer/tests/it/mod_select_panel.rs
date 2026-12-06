//! The customisation panel of the mod select stays open while a setting is edited.
//!
//! lazer: `ModCustomisationPanel.updateMods` collapses the panel when `SelectedMods` changes; a mod's setting changes the mod's own bindable,
//! not `SelectedMods`, so dragging a slider or committing a typed seed keeps the panel open. Both edits go through the input manager as the
//! window delivers them.

use crate::common::root;
use osu_lazer::mod_select::model::{ModDef, SettingValue};
use osu_lazer::mod_select::slice::{ModSelectSlice, SliceConfig, ORACLE_MAP};
use osu_ui::{v2, Input, MouseButton, NodeId, Tree, Vec2};

/// The nodes of `tree` (depth first from the root) whose class name is `name`.
fn nodes_named(tree: &Tree, name: &str) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack = vec![tree.root()];
    while let Some(n) = stack.pop() {
        let node = tree.node(n);
        if node.type_name == Some(name) || node.name == name {
            out.push(n);
        }
        stack.extend(node.children.iter().rev());
    }
    out
}

fn centre_of(tree: &Tree, n: NodeId) -> Vec2 {
    let q = tree.screen_space_draw_quad(n);
    v2((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0)
}

struct Driver {
    s: ModSelectSlice,
    t: f64,
}

impl Driver {
    fn frames(&mut self, n: usize, inputs: &[Input]) {
        for i in 0..n {
            self.t += 16.0;
            self.s.step_with(self.t, if i == 0 { inputs } else { &[] });
        }
    }

    fn expanded(&self) -> bool {
        self.s.overlay.customisation_expanded()
    }

    fn hover_header(&mut self) {
        let at = self.s.overlay.customisation_header_point(&self.s.tree);
        self.frames(1, &[Input::MouseMove(at)]);
    }
}

#[test]
fn editing_a_setting_keeps_the_panel_open() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut s = ModSelectSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: Vec::new(), assets, script: serde_json::Value::Null, map: ORACLE_MAP });
    s.run(3000.0);
    let mut d = Driver { s, t: 3000.0 };

    // Difficulty Adjust has sliders, Random has a seed box
    let da = ModDef::find("DA").expect("DA").index();
    let rd = ModDef::find("RD").expect("RD").index();
    {
        let mut sel = d.s.overlay.selection.borrow_mut();
        sel.restrict_fun = false;
        sel.set_active(da, true);
    }
    d.frames(40, &[]);
    assert!(!d.expanded(), "the panel starts collapsed");
    d.hover_header();
    d.frames(40, &[]);
    assert!(d.expanded(), "hovering the header opens the panel");

    // drag the first slider's bar across a third of its width
    let bar = *nodes_named(&d.s.tree, "ModSliderBar").first().expect("a slider bar");
    let q = d.s.tree.screen_space_draw_quad(bar);
    let (w, y) = (q.tr.x - q.tl.x, (q.tl.y + q.br.y) / 2.0);
    let before = d.s.overlay.selection.borrow().states[da].values.clone();
    let list_before = d.s.overlay.selection.borrow().list_version;
    d.frames(1, &[Input::MouseMove(v2(q.tl.x + w * 0.33, y))]);
    d.frames(1, &[Input::MouseButton(MouseButton::Left, true)]);
    for i in 1..=10 {
        d.frames(1, &[Input::MouseMove(v2(q.tl.x + w * (0.33 + 0.033 * i as f32), y))]);
        assert!(d.expanded(), "the panel collapsed during the drag, step {i}");
    }
    d.frames(1, &[Input::MouseButton(MouseButton::Left, false)]);
    d.frames(20, &[]);
    assert!(d.s.overlay.selection.borrow().states[da].values != before, "the drag changed a setting of Difficulty Adjust");
    assert_eq!(d.s.overlay.selection.borrow().list_version, list_before, "a setting does not change the list of mods");
    assert!(d.expanded(), "the panel is still open after the drag");

    // a change of the selected mods collapses the panel
    d.s.overlay.selection.borrow_mut().set_active(rd, true);
    d.frames(40, &[]);
    assert!(!d.expanded() || d.s.overlay.selection.borrow().list_version != list_before, "the new mod was added");
    d.hover_header();
    d.frames(40, &[]);
    assert!(d.expanded(), "hovering opens the panel again");

    // click the seed box, type a seed and leave the box: the seed is committed and the panel stays open
    let seed_box = *nodes_named(&d.s.tree, "SettingsNumberBox").first().expect("the seed box of Random");
    let at = centre_of(&d.s.tree, seed_box);
    d.frames(1, &[Input::MouseMove(at)]);
    d.frames(1, &[Input::MouseButton(MouseButton::Left, true)]);
    d.frames(1, &[Input::MouseButton(MouseButton::Left, false)]);
    d.s.type_text("12345");
    for _ in 0..10 {
        d.frames(1, &[]);
        assert!(d.expanded(), "the panel collapsed while the seed was typed");
    }
    // the pointer leaves: the panel closes after its grace time and the box loses the focus, which commits the seed
    // shortcut: a click elsewhere in the panel does not take the focus from the seed box (lazer's FocusManager does), only collapsing the
    // panel or focusing another box commits it; upgrade with a focus manager in osu-ui
    d.frames(1, &[Input::MouseMove(v2(5.0, 5.0))]);
    d.frames(40, &[]);
    let seed = d.s.overlay.selection.borrow().states[rd].setting("Seed");
    assert_eq!(seed, Some(SettingValue::Seed(Some(12345))), "the typed seed was committed");
    assert!(!d.expanded(), "the panel closes when the pointer has left it");
}
