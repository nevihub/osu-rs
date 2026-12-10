//! The collection dropdown of the filter control: the user's collections as rows, a click on a row filters the carousel to that collection's
//! difficulties, and "Manage collections..." rolls the selection back and opens the manage dialog.
//!
//! lazer: osu.Game/Screens/Select/CollectionDropdown.cs (`collectionsChanged`, `selectionChanged`), BeatmapCarouselFilterMatching.CheckCriteriaMatch
//! (`CollectionBeatmapMD5Hashes`). The pointer goes through the host's input path, as the window delivers it.

use osu_lazer::song_select::data::{CollectionInfo, DifficultyInfo, SetInfo};
use osu_lazer::song_select::host::{HostEvent, HostKey, SongSelectHost};
use osu_ui::{MouseButton, NodeId, Tree};
use std::path::PathBuf;

fn sets() -> Vec<SetInfo> {
    ["A", "B", "C"]
        .iter()
        .enumerate()
        .map(|(i, md5)| {
            let mut s = SetInfo::new(i as u64 + 1, &format!("Song {md5}"), "Artist", "Mapper");
            s.difficulties.push(DifficultyInfo { name: "Normal".into(), md5: md5.to_string(), ..Default::default() });
            s
        })
        .collect()
}

fn host() -> Option<SongSelectHost> {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(SongSelectHost::new(osu_lazer::results::slice::load_results_fonts(&assets), &assets, [1366.0, 768.0], sets()))
}

fn run(h: &mut SongSelectHost, t: &mut f64, ms: f64) {
    let until = *t + ms;
    while *t < until {
        h.frame(*t);
        *t += 4.0;
    }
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

fn click(h: &mut SongSelectHost, t: &mut f64, node: NodeId) {
    let q = h.tree.screen_space_draw_quad(node);
    h.mouse_move((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
    run(h, t, 40.0);
    h.mouse_button(MouseButton::Left, true);
    run(h, t, 40.0);
    h.mouse_button(MouseButton::Left, false);
    run(h, t, 40.0);
}

#[test]
fn choosing_a_collection_filters_the_carousel() {
    let Some(mut h) = host() else { return };
    let collections = [
        CollectionInfo { id: "id-zeta".into(), name: "zeta".into(), md5s: vec!["B".into()] },
        CollectionInfo { id: "id-alpha".into(), name: "Alpha".into(), md5s: vec!["A".into(), "C".into()] },
    ];
    h.set_collections(&collections);
    let mut t = 0.0;
    run(&mut h, &mut t, 1500.0);
    assert_eq!(h.screen.model.displayable_items(), 3, "three sets with a difficulty each, no filter");

    let root = h.screen.filter.root;
    let dd = find(&h.tree, root, "CollectionDropdown")[0];
    // the rows: All beatmaps, the collections by name, Manage collections...
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    assert_eq!(rows.len(), 4);
    let labels: Vec<String> = rows
        .iter()
        .map(|r| {
            let texts = find(&h.tree, *r, "TruncatingSpriteText");
            h.tree.node(texts[0]).text.as_ref().map(|t| t.text.clone()).unwrap_or_default()
        })
        .collect();
    assert_eq!(labels, ["All beatmaps", "Alpha", "zeta", "Manage collections..."]);

    // open the menu with a click on the header, choose "Alpha"
    let header = find(&h.tree, dd, "ClickHandler")[0];
    click(&mut h, &mut t, header);
    // the menu opens over 300 ms (`OsuDropdownMenu.UpdateSize`): its rows are clicked once it is open
    run(&mut h, &mut t, 500.0);
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    click(&mut h, &mut t, rows[1]);
    run(&mut h, &mut t, 1500.0);
    assert_eq!(h.screen.filter.selected_collection(), Some("Alpha"));
    let n = h.screen.model.displayable_items();
    assert_eq!(n, 2, "Alpha holds A and C");

    // "Manage collections..." rolls the selection back and opens the manage dialog (lazer's selectionChanged)
    click(&mut h, &mut t, header);
    run(&mut h, &mut t, 500.0);
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    click(&mut h, &mut t, rows[3]);
    run(&mut h, &mut t, 1000.0);
    assert_eq!(h.screen.filter.selected_collection(), Some("Alpha"), "the manage row never becomes the filter");
    assert!(h.collections_open(), "the manage dialog opened");

    // Escape closes the dialog (its pop-out commits the boxes); then back to "All beatmaps"
    h.key(HostKey::Escape, true);
    h.key(HostKey::Escape, false);
    run(&mut h, &mut t, 500.0);
    assert!(!h.collections_open(), "Escape closed the manage dialog");
    click(&mut h, &mut t, header);
    run(&mut h, &mut t, 500.0);
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    click(&mut h, &mut t, rows[0]);
    run(&mut h, &mut t, 1500.0);
    assert_eq!(h.screen.filter.selected_collection(), None);
    assert_eq!(h.screen.model.displayable_items(), 3);
}

/// lazer: `CollectionDropdown.DrawableCollectionMenuItem`: the `NoFocusChangeIconButton` on a collection's row
/// shows a plus (or a minus while the selected beatmap is in the collection); clicking it adds or removes the
/// selected beatmap's MD5 (`addOrRemove`) without choosing the row.
#[test]
fn the_plus_button_adds_and_removes_the_selected_beatmap() {
    let Some(mut h) = host() else { return };
    let collections = [
        CollectionInfo { id: "id-alpha".into(), name: "Alpha".into(), md5s: vec!["B".into()] },
        CollectionInfo { id: "id-zeta".into(), name: "zeta".into(), md5s: vec!["A".into(), "C".into()] },
    ];
    h.set_collections(&collections);
    let mut t = 0.0;
    run(&mut h, &mut t, 1500.0);
    // the selected beatmap is set "A": in zeta, not in Alpha
    h.screen.set_global_beatmap(&mut h.tree, Some((0, 0)));
    run(&mut h, &mut t, 200.0);

    let dd = find(&h.tree, h.screen.filter.root, "CollectionDropdown")[0];
    let header = find(&h.tree, dd, "ClickHandler")[0];
    click(&mut h, &mut t, header);
    run(&mut h, &mut t, 500.0);
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    assert_eq!(rows.len(), 4);
    let buttons = find(&h.tree, rows[1], "NoFocusChangeIconButton");
    assert_eq!(buttons.len(), 1, "Alpha's row has the +/- button");
    let mut events = click_events(&mut h, &mut t, buttons[0]);
    events.extend(run_events(&mut h, &mut t, 200.0));
    let toggled = events.iter().find_map(|e| match e {
        HostEvent::CollectionToggled(c) => Some(c.clone()),
        _ => None,
    });
    let toggled = toggled.expect("the click reported the toggled collection for saving");
    assert_eq!(toggled.id, "id-alpha");
    assert!(toggled.md5s.contains(&"A".to_string()) && toggled.md5s.contains(&"B".to_string()), "{:?}", toggled.md5s);
    assert_eq!(h.screen.filter.selected_collection(), None, "the button does not choose the row");
    assert!(h.screen.filter.dropdown_open(), "the menu stays open");

    // Alpha now holds A and B: choosing it shows both.
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    click(&mut h, &mut t, rows[1]);
    run(&mut h, &mut t, 1500.0);
    assert_eq!(h.screen.filter.selected_collection(), Some("Alpha"));
    assert_eq!(h.screen.model.matched_beatmaps, 2, "Alpha holds A and B now");

    // Clicking the button again removes A.
    click(&mut h, &mut t, header);
    run(&mut h, &mut t, 500.0);
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    let buttons = find(&h.tree, rows[1], "NoFocusChangeIconButton");
    let mut events = click_events(&mut h, &mut t, buttons[0]);
    events.extend(run_events(&mut h, &mut t, 200.0));
    let toggled = events.iter().find_map(|e| match e {
        HostEvent::CollectionToggled(c) => Some(c.clone()),
        _ => None,
    });
    let toggled = toggled.expect("the second click reported the toggled collection");
    assert_eq!(toggled.md5s, vec!["B".to_string()], "{:?}", toggled.md5s);
    run(&mut h, &mut t, 1500.0);
    assert_eq!(h.screen.model.matched_beatmaps, 1, "Alpha holds only B again");
}

fn run_events(h: &mut SongSelectHost, t: &mut f64, ms: f64) -> Vec<HostEvent> {
    let mut out = Vec::new();
    let until = *t + ms;
    while *t < until {
        out.extend(h.frame(*t));
        *t += 4.0;
    }
    out
}

fn click_events(h: &mut SongSelectHost, t: &mut f64, node: NodeId) -> Vec<HostEvent> {
    let q = h.tree.screen_space_draw_quad(node);
    h.mouse_move((q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0);
    let mut out = run_events(h, t, 40.0);
    h.mouse_button(MouseButton::Left, true);
    out.extend(run_events(h, t, 40.0));
    h.mouse_button(MouseButton::Left, false);
    out.extend(run_events(h, t, 40.0));
    out
}

fn header_text(h: &SongSelectHost, dd: NodeId) -> String {
    let header = find(&h.tree, dd, "ShearedDropdownHeader")[0];
    let texts = find(&h.tree, header, "TruncatingSpriteText");
    h.tree.node(texts[0]).text.as_ref().map(|t| t.text.clone()).unwrap_or_default()
}

#[test]
fn collection_filter_restores_across_restart_rename_and_removal() {
    let Some(mut h) = host() else { return };
    let collections = [
        CollectionInfo { id: "id-zeta".into(), name: "zeta".into(), md5s: vec!["B".into()] },
        CollectionInfo { id: "id-alpha".into(), name: "Alpha".into(), md5s: vec!["A".into(), "C".into()] },
    ];
    h.set_collections(&collections);
    let mut t = 0.0;
    run(&mut h, &mut t, 1500.0);

    // Pick "Alpha" and capture the emitted saved collection ID.
    let dd = find(&h.tree, h.screen.filter.root, "CollectionDropdown")[0];
    let header = find(&h.tree, dd, "ClickHandler")[0];
    click(&mut h, &mut t, header);
    run(&mut h, &mut t, 500.0);
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    let mut events = click_events(&mut h, &mut t, rows[1]);
    events.extend(run_events(&mut h, &mut t, 200.0));
    let saved_id = events.into_iter().rev().find_map(|e| match e {
        HostEvent::CollectionFilterChanged(id) => Some(id),
        _ => None,
    });
    assert_eq!(saved_id.as_deref(), Some("id-alpha"));

    // Simulate a restart: fresh host, restore saved ID before loading collections.
    let Some(mut h2) = host() else { return };
    h2.set_collection_filter(saved_id.as_deref().unwrap());
    h2.set_collections(&collections);
    let mut t2 = 0.0;
    run(&mut h2, &mut t2, 1500.0);
    assert_eq!(h2.screen.filter.selected_collection(), Some("Alpha"));
    assert_eq!(h2.screen.model.displayable_items(), 2, "restored Alpha filters to A and C");
    let dd2 = find(&h2.tree, h2.screen.filter.root, "CollectionDropdown")[0];
    assert_eq!(header_text(&h2, dd2), "Alpha");

    // Rename "Alpha" -> "omega" (same ID, moves after "zeta" in sorted order): stays selected.
    let renamed = [
        CollectionInfo { id: "id-zeta".into(), name: "zeta".into(), md5s: vec!["B".into()] },
        CollectionInfo { id: "id-alpha".into(), name: "omega".into(), md5s: vec!["A".into(), "C".into()] },
    ];
    h2.set_collections(&renamed);
    run(&mut h2, &mut t2, 500.0);
    assert_eq!(h2.screen.filter.selected_collection(), Some("omega"));
    assert_eq!(header_text(&h2, dd2), "omega");
    assert_eq!(h2.screen.model.displayable_items(), 2);

    // Remove the selected collection: falls back to "All beatmaps" and clears saved ID.
    let without_alpha = [CollectionInfo { id: "id-zeta".into(), name: "zeta".into(), md5s: vec!["B".into()] }];
    h2.set_collections(&without_alpha);
    let mut cleared = false;
    for _ in 0..50 {
        for e in h2.frame(t2) {
            if let HostEvent::CollectionFilterChanged(id) = e && id.is_empty() {
                cleared = true;
            }
        }
        t2 += 4.0;
    }
    assert!(cleared, "clearing a removed collection updates the saved setting to empty");
    assert_eq!(h2.screen.filter.selected_collection(), None);
    assert_eq!(header_text(&h2, dd2), "All beatmaps");
    run(&mut h2, &mut t2, 1500.0);
    assert_eq!(h2.screen.model.displayable_items(), 3);

    // Restarting with a stale collection ID that no longer exists also falls back to "All beatmaps".
    let Some(mut h3) = host() else { return };
    h3.set_collection_filter("id-deleted");
    h3.set_collections(&without_alpha);
    let mut t3 = 0.0;
    let mut cleared_on_start = false;
    for _ in 0..50 {
        for e in h3.frame(t3) {
            if let HostEvent::CollectionFilterChanged(id) = e && id.is_empty() {
                cleared_on_start = true;
            }
        }
        t3 += 4.0;
    }
    assert!(cleared_on_start);
    assert_eq!(h3.screen.filter.selected_collection(), None);
    run(&mut h3, &mut t3, 1500.0);
    assert_eq!(h3.screen.model.displayable_items(), 3);
}
