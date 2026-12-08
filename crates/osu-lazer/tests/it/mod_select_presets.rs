//! The mod select's "Personal Presets" column: a panel per preset (lazer's read-only ones and osu-rs's own), a click selects the preset's mods
//! and a second one deselects them, the add button saves the selected mods as a new preset, and the menu's "Delete" removes an own preset only.
//!
//! lazer: osu.Game/Overlays/Mods/ModPresetColumn.cs, ModPresetPanel.cs, AddPresetButton.cs. The pointer goes through the host's input path.

use osu_lazer::mod_select::model::Mod;
use osu_lazer::mod_select::presets::{lazer_preset, ModPreset, PresetSource};
use osu_lazer::song_select::data::{DifficultyInfo, SetInfo};
use osu_lazer::song_select::footer_slice::ORACLE_MAP;
use osu_lazer::song_select::host::{HostEvent, HostKey, SongSelectHost};
use osu_ui::{MouseButton, NodeId, Tree};
use std::path::PathBuf;

fn host() -> Option<SongSelectHost> {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut set = SetInfo::new(1, "Song", "Artist", "Mapper");
    set.difficulties.push(DifficultyInfo { name: "Normal".into(), md5: "A".into(), ..Default::default() });
    Some(SongSelectHost::new(osu_lazer::results::slice::load_results_fonts(&assets), &assets, [1366.0, 768.0], vec![set]))
}

fn run(h: &mut SongSelectHost, t: &mut f64, ms: f64) -> Vec<HostEvent> {
    let until = *t + ms;
    let mut out = Vec::new();
    while *t < until {
        out.extend(h.frame(*t));
        *t += 4.0;
    }
    out
}

fn find(tree: &Tree, from: NodeId, name: &str) -> Vec<NodeId> {
    let mut out = Vec::new();
    let mut stack = vec![from];
    while let Some(n) = stack.pop() {
        let node = tree.node(n);
        if node.type_name == Some(name) || node.name == name {
            out.push(n);
        }
        stack.extend(node.children.iter().rev());
    }
    out
}

fn text_of(tree: &Tree, from: NodeId) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![from];
    while let Some(n) = stack.pop() {
        let node = tree.node(n);
        if node.alpha > 0.0 && let Some(t) = node.text.as_ref() {
            out.push(t.text.clone());
        }
        stack.extend(node.children.iter().rev());
    }
    out
}

fn click(h: &mut SongSelectHost, t: &mut f64, node: NodeId, button: MouseButton) -> Vec<HostEvent> {
    let q = h.tree.screen_space_draw_quad(node);
    h.mouse_move((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
    let mut out = run(h, t, 40.0);
    h.mouse_button(button, true);
    out.extend(run(h, t, 40.0));
    h.mouse_button(button, false);
    out.extend(run(h, t, 40.0));
    out
}

fn acronyms(events: &[HostEvent]) -> Option<Vec<&str>> {
    events.iter().rev().find_map(|e| if let HostEvent::ModsChanged(m) = e { Some({ let mut v: Vec<&str> = m.iter().map(Mod::acronym).collect(); v.sort(); v }) } else { None })
}

fn own_names(events: &[HostEvent]) -> Option<Vec<String>> {
    events.iter().rev().find_map(|e| if let HostEvent::PresetsChanged(p) = e { Some(p.iter().map(|p| p.name.clone()).collect()) } else { None })
}

fn panel_of(h: &SongSelectHost, name: &str) -> NodeId {
    find(&h.tree, h.tree.root(), "ModPresetPanel").into_iter().find(|p| text_of(&h.tree, *p).iter().any(|t| t == name)).unwrap_or_else(|| panic!("no preset panel {name}"))
}

#[test]
fn search_filters_presets_by_name_description_and_mods() {
    let Some(mut h) = host() else { return };
    h.set_presets(vec![
        lazer_preset("First", "night practice", r#"[{"acronym":"HD"}]"#).unwrap(),
        lazer_preset("Second", "day practice", r#"[{"acronym":"HR"}]"#).unwrap(),
    ]);
    let mut t = 0.0;
    run(&mut h, &mut t, 500.0);
    h.open_mods(&[], ORACLE_MAP);
    run(&mut h, &mut t, 2500.0);
    let first = panel_of(&h, "First");
    let second = panel_of(&h, "Second");
    h.type_text("night hidden");
    run(&mut h, &mut t, 100.0);
    assert_eq!(h.tree.node(first).alpha, 1.0);
    assert_eq!(h.tree.node(second).alpha, 0.0);
}

#[test]
fn preset_panels_select_add_and_delete() {
    let Some(mut h) = host() else { return };
    let lazer = lazer_preset("HDDT", "from lazer", r#"[{"acronym":"HD"},{"acronym":"DT"}]"#).unwrap();
    assert_eq!(lazer.source, PresetSource::Lazer);
    let own = ModPreset { name: "Own HR".into(), description: String::new(), mods: lazer_preset("x", "", r#"[{"acronym":"HR"}]"#).unwrap().mods, source: PresetSource::Own };
    h.set_presets(vec![own, lazer]);
    let mut t = 0.0;
    run(&mut h, &mut t, 500.0);
    h.open_mods(&[], ORACLE_MAP);
    run(&mut h, &mut t, 2500.0);

    // in lazer's order: by name
    let panels = find(&h.tree, h.tree.root(), "ModPresetPanel");
    assert_eq!(panels.len(), 2);
    let first = panel_of(&h, "HDDT");
    let second = panel_of(&h, "Own HR");
    assert!(h.tree.screen_space_draw_quad(first).tl.y < h.tree.screen_space_draw_quad(second).tl.y);

    // a click selects the preset's mods, a second click deselects them
    let events = click(&mut h, &mut t, first, MouseButton::Left);
    assert_eq!(acronyms(&events), Some(vec!["DT", "HD"]));
    let events = click(&mut h, &mut t, first, MouseButton::Left);
    assert_eq!(acronyms(&events), Some(vec![]));

    // the add button needs selected mods: with none it does nothing
    let add = find(&h.tree, h.tree.root(), "AddPresetButton")[0];
    let events = click(&mut h, &mut t, add, MouseButton::Left);
    assert_eq!(own_names(&events), None);
    click(&mut h, &mut t, first, MouseButton::Left);
    // the add button opens `AddPresetPopover`: nothing is saved until it is told to
    let events = click(&mut h, &mut t, add, MouseButton::Left);
    assert_eq!(own_names(&events), None);
    assert_eq!(find(&h.tree, h.tree.root(), "AddPresetPopover").len(), 1);
    // the create button is disabled while the name is blank: Enter does nothing
    h.key(HostKey::Enter, true);
    h.key(HostKey::Enter, false);
    let events = run(&mut h, &mut t, 100.0);
    assert_eq!(own_names(&events), None);
    // the name box has the focus; Tab moves to the description, a click on a box focuses it
    h.type_text("My preset");
    h.key(HostKey::Tab, true);
    h.key(HostKey::Tab, false);
    h.type_text("slow and steady");
    run(&mut h, &mut t, 100.0);
    let texts = text_of(&h.tree, find(&h.tree, h.tree.root(), "AddPresetPopover")[0]).concat();
    assert!(texts.contains("My preset") && texts.contains("slow and steady"), "{texts:?}");
    h.key(HostKey::Enter, true);
    h.key(HostKey::Enter, false);
    let events = run(&mut h, &mut t, 100.0);
    let created: Vec<(String, String)> = events.iter().rev().find_map(|e| if let HostEvent::PresetsChanged(p) = e { Some(p.iter().map(|p| (p.name.clone(), p.description.clone())).collect()) } else { None }).expect("created");
    assert_eq!(created, vec![("My preset".to_string(), "slow and steady".to_string()), ("Own HR".to_string(), String::new())], "lazer's own are not listed");
    run(&mut h, &mut t, 800.0);
    assert_eq!(find(&h.tree, h.tree.root(), "ModPresetPanel").len(), 3);
    assert!(find(&h.tree, h.tree.root(), "AddPresetPopover").is_empty() || h.tree.node(find(&h.tree, h.tree.root(), "AddPresetPopover")[0]).alpha == 0.0, "the popover hid itself");

    // lazer's preset cannot be deleted: its menu item is greyed out
    let lazer_panel = panel_of(&h, "from lazer");
    click(&mut h, &mut t, lazer_panel, MouseButton::Right);
    let items = find(&h.tree, h.tree.root(), "DrawableOsuMenuItem");
    let labels: Vec<String> = items.iter().map(|i| text_of(&h.tree, *i).concat()).collect();
    assert_eq!(labels, ["Edit...", "Delete"]);
    let events = click(&mut h, &mut t, items[1], MouseButton::Left);
    assert_eq!(own_names(&events), None);

    // an own preset can
    let own_panel = panel_of(&h, "Own HR");
    click(&mut h, &mut t, own_panel, MouseButton::Right);
    let items = find(&h.tree, h.tree.root(), "DrawableOsuMenuItem");
    let events = click(&mut h, &mut t, items[1], MouseButton::Left);
    assert_eq!(own_names(&events), Some(vec!["My preset".to_string()]));
    assert_eq!(find(&h.tree, h.tree.root(), "ModPresetPanel").len(), 2);
}

#[test]
fn late_presets_cannot_retarget_an_open_delete_menu() {
    let Some(mut h) = host() else { return };
    let make = |name| lazer_preset(name, "", r#"[{"acronym":"HD"}]"#).unwrap();
    let own = |name| ModPreset { source: PresetSource::Own, ..make(name) };
    let (beta, zulu) = (own("Beta"), own("Zulu"));
    h.set_presets(vec![beta.clone(), zulu.clone()]);
    let mut t = 0.0;
    run(&mut h, &mut t, 500.0);
    h.open_mods(&[], ORACLE_MAP);
    run(&mut h, &mut t, 2500.0);

    let row = panel_of(&h, "Zulu");
    click(&mut h, &mut t, row, MouseButton::Right);
    let delete = find(&h.tree, h.tree.root(), "DrawableOsuMenuItem")[1];
    assert_eq!(text_of(&h.tree, delete), ["Delete"]);

    // A background load returns a read-only preset that would shift both own rows.
    h.set_presets(vec![beta.clone(), zulu, make("Alpha")]);
    run(&mut h, &mut t, 40.0);
    assert_eq!(find(&h.tree, h.tree.root(), "ModPresetPanel").len(), 2);
    let events = click(&mut h, &mut t, delete, MouseButton::Left);
    assert_eq!(own_names(&events), Some(vec!["Beta".into()]));

    let row = panel_of(&h, "Beta");
    click(&mut h, &mut t, row, MouseButton::Right);
    assert_eq!(find(&h.tree, h.tree.root(), "DrawableOsuMenuItem").len(), 2);
    h.close_mods();
    h.set_presets(vec![beta, make("Alpha")]);
    h.open_mods(&[], ORACLE_MAP);
    run(&mut h, &mut t, 2500.0);
    panel_of(&h, "Alpha");
    panel_of(&h, "Beta");
    assert!(find(&h.tree, h.tree.root(), "DrawableOsuMenuItem").is_empty());
    assert_eq!(find(&h.tree, h.tree.root(), "ModPresetPanel").len(), 2);
}

/// Escape hides the popover and saves nothing; a name made of blanks cannot be created.
#[test]
fn the_add_preset_popover_closes_with_escape() {
    let Some(mut h) = host() else { return };
    let lazer = lazer_preset("HD", "", r#"[{"acronym":"HD"}]"#).unwrap();
    h.set_presets(vec![lazer]);
    let mut t = 0.0;
    run(&mut h, &mut t, 500.0);
    h.open_mods(&[], ORACLE_MAP);
    run(&mut h, &mut t, 2500.0);
    let panel = panel_of(&h, "HD");
    click(&mut h, &mut t, panel, MouseButton::Left);
    let add = find(&h.tree, h.tree.root(), "AddPresetButton")[0];
    click(&mut h, &mut t, add, MouseButton::Left);
    assert_eq!(find(&h.tree, h.tree.root(), "AddPresetPopover").len(), 1);
    h.type_text("   ");
    h.key(HostKey::Enter, true);
    h.key(HostKey::Enter, false);
    let events = run(&mut h, &mut t, 100.0);
    assert_eq!(own_names(&events), None, "blank names are not created");
    h.key(HostKey::Escape, true);
    h.key(HostKey::Escape, false);
    let events = run(&mut h, &mut t, 800.0);
    assert_eq!(own_names(&events), None);
    assert!(find(&h.tree, h.tree.root(), "AddPresetPopover").is_empty());
    assert!(h.mods_open(), "Escape closed the popover, not the overlay");
}
