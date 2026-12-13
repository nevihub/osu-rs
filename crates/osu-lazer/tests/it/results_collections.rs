//! Lazer's own collection membership, button and menu, including the same menu reopened after editing.
use crate::common::{python, root};
use osu_lazer::results::events::ResultsEvent;
use osu_lazer::results::screen::ScreenConfig;
use osu_lazer::results::slice::{ResultsSlice, SliceConfig, oracle_score};
use osu_lazer::results::Config;
use osu_lazer::song_select::data::CollectionInfo;
use osu_lazer::song_select::collections::CollectionChange;
use serde_json::{Value, json};

fn slice(events: Value, snapshot_times: Vec<f64>) -> ResultsSlice {
    ResultsSlice::new(SliceConfig {
        width: 1280, height: 720, snapshot_times, assets: root().join(".assets/lazer"),
        script: json!({"events":events}), score: oracle_score(), screen: ScreenConfig::default(),
        config: Config { prefer_unicode: false, prefer_24_hour: true },
    })
}

fn collection_trees(mut doc: Value) -> Value {
    for snap in doc["snapshots"].as_array_mut().unwrap() {
        let nodes = snap["nodes"].as_array_mut().unwrap();
        let roots: Vec<_> = nodes.iter().filter(|n| matches!(n["type"].as_str(), Some("CollectionPopover" | "CollectionButton")))
            .map(|n| n["path"].as_str().unwrap().to_owned()).collect();
        // --only-present walks into a parent only when the parent itself is present.
        let mut hidden: Option<String> = None;
        nodes.retain(|n| {
            let path = n["path"].as_str().unwrap();
            if hidden.as_ref().is_some_and(|p| path.starts_with(p)) { return false }
            hidden = (n["present"] != true).then(|| format!("{path}."));
            hidden.is_none() && roots.iter().any(|r| path == r || path.strip_prefix(r).is_some_and(|p| p.starts_with('.')))
        });
        assert!(nodes.iter().any(|n| n["type"] == "CollectionButton"));
        snap["node_count"] = nodes.len().into();
    }
    doc
}

#[test]
fn toggling_and_reopening_matches_the_results_collection_oracle() {
    let golden = root().join("reference/golden/results-collections/results.json");
    let Some(py) = python() else { skipped!("needs python"); return };
    if !golden.exists() || !root().join(".assets/lazer").exists() {
        skipped!("needs results-collections and lazer assets");
        return;
    }
    let doc: Value = serde_json::from_slice(&std::fs::read(golden).unwrap()).unwrap();
    let snaps = doc["snapshots"].as_array().unwrap();
    let initial = &snaps[0]["collections"];
    let md5 = initial["md5"].as_str().unwrap();
    let mut list: Vec<_> = initial["entries"].as_array().unwrap().iter().map(|e| CollectionInfo {
        name: e["name"].as_str().unwrap().to_owned(),
        id: e["id"].as_str().unwrap().to_owned(),
        md5s: if e["member"] == true { vec![md5.to_owned()] } else { Vec::new() },
    }).collect();
    let mut script = doc["script"].clone();
    for e in script.as_array_mut().unwrap().iter_mut().filter(|e| e["to"] == "CollectionButton") {
        let input = doc["trace"].as_array().unwrap().iter().find(|i| i["kind"] == "input" && i["input"] == "move" && i["t"] == e["t"]).unwrap();
        e["x"] = input["x"].clone();
        e["y"] = input["y"].clone();
    }
    let mut s = slice(script, snaps.iter().map(|s| s["time"].as_f64().unwrap()).collect());
    // Feed only the initial state. The screen has to emit each edit with its ID and all unaffected hashes.
    let mut shuffled = list.clone();
    shuffled.reverse();
    for c in &mut shuffled { c.md5s.push("other-map".to_owned()); }
    s.screen.set_collections(&mut s.tree, md5, &shuffled);
    let mut t = 0;
    let mut changes = Vec::new();
    for snap in snaps {
        while t <= snap["time"].as_u64().unwrap() {
            s.step(t as f64);
            for (_, e) in s.events.drain(..) {
                if let ResultsEvent::CollectionsChanged(CollectionChange::Toggled(c)) = e {
                    changes.push((t, c.name.clone()));
                    assert!(c.md5s.iter().any(|h| h == "other-map"));
                    let i = list.iter().position(|item| item.id == c.id).unwrap();
                    list[i] = c;
                } else {
                    assert!(!matches!(e, ResultsEvent::Back | ResultsEvent::CollectionsChanged(_)));
                }
            }
            t += doc["step_ms"].as_u64().unwrap();
        }
        let entries: Vec<_> = list.iter().map(|c| json!({"name":c.name, "id":c.id, "member":c.md5s.iter().any(|m| m == md5)})).collect();
        assert_eq!(json!({"entries":entries, "md5":md5}), snap["collections"], "t={}, edits={changes:?}, samples={:?}", snap["time"], s.samples);
    }
    assert_eq!(changes, [(2200, "Favourites".to_owned()), (3200, "Practice".to_owned())]);
    let dir = std::env::temp_dir().join(format!("osu-rs-result-collections-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (want, got) = (dir.join("oracle.json"), dir.join("ours.json"));
    std::fs::write(&want, collection_trees(doc).to_string()).unwrap();
    std::fs::write(&got, collection_trees(s.document("results")).to_string()).unwrap();
    let out = py.command().args(["-I", "tools/ui-compare/ui_compare.py", "tree"]).arg(&want).arg(&got)
        .args(["--show", "30"]).current_dir(root()).output().unwrap();
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("PASS"), "{dir:?}\n{}{}",
        String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let _ = std::fs::remove_dir_all(&dir);
}

use osu_ui::{Input, Key, MouseButton, NodeId, Tree, Vec2, v2};

fn find(s: &ResultsSlice, kind: &str, index: usize) -> NodeId {
    fn walk(tree: &Tree, parent: NodeId, kind: &str, result: &mut Vec<NodeId>) {
        if tree.node(parent).type_name == Some(kind) {
            result.push(parent);
        }
        for &c in &tree.node(parent).children {
            walk(tree, c, kind, result);
        }
    }
    let mut nodes = Vec::new();
    walk(&s.tree, s.screen.root, kind, &mut nodes);
    *nodes.get(index).unwrap_or_else(|| panic!("no {kind} #{index}, found {}", nodes.len()))
}

fn at(s: &ResultsSlice, kind: &str, index: usize) -> Vec2 {
    let q = s.tree.screen_space_draw_quad(find(s, kind, index));
    v2((q.tl.x + q.br.x) * 0.5, (q.tl.y + q.br.y) * 0.5)
}

fn send(s: &mut ResultsSlice, inputs: &[Input]) {
    let t = s.time() + 20.0;
    s.input.update(&mut s.tree, t, inputs);
    s.step(t);
}

fn settle(s: &mut ResultsSlice) {
    for _ in 0..40 {
        s.step(s.time() + 20.0);
    }
}

fn click(s: &mut ResultsSlice, kind: &str, index: usize) {
    send(s, &[Input::MouseMove(at(s, kind, index))]);
    send(s, &[Input::MouseButton(MouseButton::Left, true)]);
    send(s, &[Input::MouseButton(MouseButton::Left, false)]);
    settle(s);
}

fn open(list: &[CollectionInfo]) -> ResultsSlice {
    let mut s = slice(json!([]), vec![]);
    s.screen.set_collections(&mut s.tree, "played", list);
    s.step(0.0);
    settle(&mut s);
    settle(&mut s);
    click(&mut s, "CollectionButton", 0);
    s
}

#[test]
fn manage_opens_over_results_and_creates_the_first_collection() {
    if !root().join(".assets/lazer").exists() { skipped!("needs lazer assets"); return }
    let mut s = open(&[]);
    click(&mut s, "DrawableOsuMenuItem", 0);
    assert!(s.screen.collection_editor().is_some());
    click(&mut s, "ItemTextBox", 0);
    let editor = s.screen.collection_editor().unwrap();
    editor.type_text(&mut s.tree, "練習");
    s.screen.collection_manager().unwrap().key(&mut s.tree, &mut s.input, Key::ENTER, true);
    settle(&mut s);
    let creations: Vec<_> = s.events.iter().filter_map(|(_, e)| match e {
        ResultsEvent::CollectionsChanged(CollectionChange::Created(c)) => Some(c),
        _ => None,
    }).collect();
    assert_eq!(creations.len(), 1);
    assert_eq!(creations[0].name, "練習");
    assert!(creations[0].md5s.is_empty());
    let id = creations[0].id.clone();
    s.screen.collection_manager().unwrap().key(&mut s.tree, &mut s.input, Key::ESCAPE, true);
    settle(&mut s);
    assert!(s.screen.collection_manager().is_none());
    click(&mut s, "CollectionButton", 0);
    click(&mut s, "DrawableStatefulMenuItem", 0);
    assert!(s.events.iter().any(|(_, e)| matches!(e, ResultsEvent::CollectionsChanged(CollectionChange::Toggled(c))
        if c.id == id && c.md5s == ["played"])));
    assert!(!s.events.iter().any(|(_, e)| matches!(e, ResultsEvent::Back | ResultsEvent::Retry | ResultsEvent::StatisticsToggled { .. })));
}

#[test]
fn long_collection_menus_scroll_and_escape_dismisses_only_the_popover() {
    if !root().join(".assets/lazer").exists() { skipped!("needs lazer assets"); return }
    let list = (0..30).map(|i| CollectionInfo { id: i.to_string(), name: format!("Group {i:02}"), md5s: vec![] }).collect::<Vec<_>>();
    let mut s = open(&list);
    let menu = find(&s, "OsuMenu", 0);
    assert_eq!(s.tree.draw_size(menu).y, 375.0);
    let centre = at(&s, "OsuMenu", 0);
    let before = at(&s, "DrawableStatefulMenuItem", 29).y;
    send(&mut s, &[Input::MouseMove(centre), Input::Scroll { delta: v2(0.0, -12.0), precise: false }]);
    settle(&mut s);
    let after = at(&s, "DrawableStatefulMenuItem", 29).y;
    assert!(after < before && after < s.tree.screen_space_draw_quad(menu).br.y, "{before} -> {after}");
    click(&mut s, "DrawableStatefulMenuItem", 29);
    assert!(s.events.iter().any(|(_, e)| matches!(e, ResultsEvent::CollectionsChanged(CollectionChange::Toggled(c))
        if c.id == "29" && c.md5s == ["played"])));
    send(&mut s, &[Input::Key(Key::ESCAPE, true), Input::Key(Key::ESCAPE, false)]);
    settle(&mut s);
    assert_eq!(s.samples.iter().filter(|(_, name)| name == "UI/overlay-pop-out").count(), 1);
    assert!(!s.events.iter().any(|(_, e)| matches!(e, ResultsEvent::Back)));
}

#[test]
fn aborting_a_delete_hold_never_removes_a_populated_collection() {
    if !root().join(".assets/lazer").exists() { skipped!("needs lazer assets"); return }
    let mut s = open(&[CollectionInfo { id: "one".into(), name: "Favourites".into(), md5s: vec!["played".into()] }]);
    click(&mut s, "DrawableOsuMenuItem", 0);
    let mut pos = at(&s, "DeleteButton", 0);
    pos.x += 10.0;
    send(&mut s, &[Input::MouseMove(pos)]);
    send(&mut s, &[Input::MouseButton(MouseButton::Left, true)]);
    send(&mut s, &[Input::MouseButton(MouseButton::Left, false)]);
    settle(&mut s);
    assert!(s.screen.collection_editor().is_none(), "confirmation has focus");
    let confirm = at(&s, "PopupDialogDangerousButton", 0);
    send(&mut s, &[Input::MouseMove(confirm)]);
    send(&mut s, &[Input::MouseButton(MouseButton::Left, true)]);
    for _ in 0..10 { send(&mut s, &[]); }
    let now = s.time();
    s.screen.collection_manager().unwrap().abort_hold(now);
    settle(&mut s);
    // The physical release was captured outside the game. Even after 500 ms this press cannot complete.
    assert!(!s.events.iter().any(|(_, e)| matches!(e, ResultsEvent::CollectionsChanged(_))));
    send(&mut s, &[Input::MouseButton(MouseButton::Left, false)]);
    settle(&mut s);
    send(&mut s, &[Input::MouseButton(MouseButton::Left, true)]);
    settle(&mut s);
    send(&mut s, &[Input::MouseButton(MouseButton::Left, false)]);
    settle(&mut s);
    assert_eq!(s.events.iter().filter(|(_, e)| matches!(e, ResultsEvent::CollectionsChanged(CollectionChange::Deleted(id)) if id == "one")).count(), 1);
    assert!(s.screen.collection_editor().unwrap().collections().is_empty());
}
