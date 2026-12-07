//! The collection dropdown of the filter control: the user's collections as rows, a click on a row filters the carousel to that collection's
//! difficulties, "Manage collections..." is greyed out.
//!
//! lazer: osu.Game/Screens/Select/CollectionDropdown.cs (`collectionsChanged`, `selectionChanged`), BeatmapCarouselFilterMatching.CheckCriteriaMatch
//! (`CollectionBeatmapMD5Hashes`). The pointer goes through the host's input path, as the window delivers it.

use osu_lazer::song_select::data::{CollectionInfo, DifficultyInfo, SetInfo};
use osu_lazer::song_select::host::SongSelectHost;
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
        CollectionInfo { name: "zeta".into(), md5s: vec!["B".into()] },
        CollectionInfo { name: "Alpha".into(), md5s: vec!["A".into(), "C".into()] },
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

    // the greyed-out "Manage collections..." row cannot be chosen
    click(&mut h, &mut t, header);
    run(&mut h, &mut t, 500.0);
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    click(&mut h, &mut t, rows[3]);
    run(&mut h, &mut t, 1000.0);
    assert_eq!(h.screen.filter.selected_collection(), Some("Alpha"));

    // the menu stays open after a click on a row that cannot be chosen; back to "All beatmaps"
    let rows = find(&h.tree, dd, "DrawableCollectionMenuItem");
    click(&mut h, &mut t, rows[0]);
    run(&mut h, &mut t, 1500.0);
    assert_eq!(h.screen.filter.selected_collection(), None);
    assert_eq!(h.screen.model.displayable_items(), 3);
}
