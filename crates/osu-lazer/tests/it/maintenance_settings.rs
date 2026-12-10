//! The Maintenance section's buttons (`osu_lazer::settings`): a delete button asks the host for the
//! dangerous-action dialog (`PanelEvent::MaintenanceDelete`, the host then pushes lazer’s
//! `MassDeleteConfirmationDialog` and deletes only on the hold-to-confirm), a restore button fires at once
//! (`PanelEvent::MaintenanceRestore`, no dialog, as in lazer), and the disabled buttons do nothing:
//! "Delete ALL skins" and "Delete ALL scores" never ship (user decision 2026-12-09 — their folders can be
//! linked to a stable/lazer folder this client does not recognise; `MaintenanceKind::shipped`), and the
//! two General buttons have no feature behind them. The deletions themselves (only osu-rs's own data goes)
//! are tested in osu-app's `maintenance` module; the section's texts against the oracle golden are in
//! `settings_oracle_b.rs` and its nodes in `settings_slice.rs`.

use osu_lazer::settings::panel::{MaintenanceKind, MaintenanceRestore, PanelEvent};
use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
use osu_ui::{v2, Input, MouseButton, NodeId, Vec2};
use crate::common::root;

/// The node of type `type_name` under `from` whose subtree shows the text `label`.
fn button_with_text(s: &SettingsSlice, type_name: &str, label: &str) -> NodeId {
    fn walk(s: &SettingsSlice, id: NodeId, type_name: &str, label: &str) -> Option<NodeId> {
        fn has_text(s: &SettingsSlice, id: NodeId, label: &str) -> bool {
            s.tree.node(id).text.as_ref().is_some_and(|t| t.text == label) || s.tree.node(id).children.iter().any(|c| has_text(s, *c, label))
        }
        if s.tree.node(id).type_name == Some(type_name) && has_text(s, id, label) {
            return Some(id);
        }
        s.tree.node(id).children.iter().find_map(|c| walk(s, *c, type_name, label))
    }
    walk(s, s.panel.root, type_name, label).unwrap_or_else(|| panic!("no {type_name} showing {label:?}"))
}

/// Scrolls the button into view (as `SettingsOverlay.ShowAtControl` does) and returns its centre.
fn centre_after_scroll(s: &mut SettingsSlice, btn: NodeId, t: f64) -> Vec2 {
    s.panel.scroll_to_control(&mut s.tree, btn);
    let mut now = t;
    for _ in 0..200 {
        s.step(now);
        now += 4.0;
    }
    s.tree.update();
    let q = s.tree.screen_space_draw_quad(btn);
    v2((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0)
}

fn click(s: &mut SettingsSlice, at: Vec2, t: f64) {
    s.input.update(&mut s.tree, t, &[Input::MouseMove(at)]);
    s.step(t);
    s.input.update(&mut s.tree, t + 4.0, &[Input::MouseButton(MouseButton::Left, true)]);
    s.step(t + 4.0);
    s.input.update(&mut s.tree, t + 8.0, &[Input::MouseButton(MouseButton::Left, false)]);
    s.step(t + 8.0);
    s.step(t + 12.0);
}

#[test]
fn maintenance_delete_asks_for_its_dialog_and_restore_fires_at_once() {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: vec![], assets, script: serde_json::Value::Null };
    let mut s = SettingsSlice::new(cfg, oracle_model());
    s.run(400.0);
    // scroll to Maintenance (the last section, index 8), as the sidebar button does
    s.panel.scroll_to_section_now(&mut s.tree, 8);
    s.step(404.0);
    s.step(420.0);
    assert!(s.panel.take_events().is_empty(), "building and scrolling asks for nothing");

    // "Delete ALL scores" and "Delete ALL skins" do not ship: built disabled (grey, like the General
    // buttons below) and unwired, so clicking either asks for nothing — no dialog can be reached.
    assert!(!MaintenanceKind::Scores.shipped() && !MaintenanceKind::Skins.shipped(), "the two bulk deletes are disabled by decision");
    for (i, label) in ["Delete ALL scores", "Delete ALL skins"].into_iter().enumerate() {
        let btn = button_with_text(&s, "DangerousSettingsButtonV2", label);
        let base = 500.0 + i as f64 * 1000.0;
        let centre = centre_after_scroll(&mut s, btn, base);
        assert!((0.0..1920.0).contains(&centre.x) && (0.0..1080.0).contains(&centre.y), "the button is on screen at {centre:?}");
        click(&mut s, centre, base + 900.0);
        assert!(s.panel.take_events().is_empty(), "{label} is disabled: it must ask for no dialog");
    }

    // "Delete ALL collections" still ships: the click asks the host for the dangerous dialog; nothing is
    // deleted by the panel.
    let btn = button_with_text(&s, "DangerousSettingsButtonV2", "Delete ALL collections");
    let centre = centre_after_scroll(&mut s, btn, 2500.0);
    assert!((0.0..1920.0).contains(&centre.x) && (0.0..1080.0).contains(&centre.y), "the button is on screen at {centre:?}");
    click(&mut s, centre, 3400.0);
    assert_eq!(s.panel.take_events(), vec![PanelEvent::MaintenanceDelete(MaintenanceKind::Collections)], "a shipped delete button asks for its dialog");

    // "Restore all recently deleted beatmaps": fires at once, no dialog in between.
    let btn = button_with_text(&s, "SettingsButtonV2", "Restore all recently deleted beatmaps");
    let centre = centre_after_scroll(&mut s, btn, 3500.0);
    click(&mut s, centre, 4400.0);
    assert_eq!(s.panel.take_events(), vec![PanelEvent::MaintenanceRestore(MaintenanceRestore::RecentlyDeletedBeatmaps)]);

    // The disabled General buttons do nothing when clicked.
    let btn = button_with_text(&s, "SettingsButtonV2", "Import files...");
    let centre = centre_after_scroll(&mut s, btn, 4500.0);
    click(&mut s, centre, 5400.0);
    assert!(s.panel.take_events().is_empty(), "a disabled button asks for nothing");
}
