//! Group headers, collections and play history on fake libraries.

use osu_library::{Collection, Library};
use osu_menu::{Action, Event, GroupMode, Key, ListRow, Menu, PreparedModel};
use std::path::Path;
use std::sync::Arc;

const DAY: i64 = 86_400_000;
const NOW: i64 = 1_800_000_000_000;

/// (title, artist, creator, date added days ago, [(difficulty, md5, stars, bpm, length_ms, last played days ago)])
type D = (&'static str, &'static str, f64, f64, f64, Option<i64>);
type S = (&'static str, &'static str, &'static str, i64, Vec<D>);

fn lib(dir: &Path, sets: &[S], collections: serde_json::Value) -> Arc<Library> {
    let sets_json: Vec<_> = sets
        .iter()
        .enumerate()
        .map(|(i, (t, a, c, added, ds))| {
            let diffs: Vec<_> = ds
                .iter()
                .map(|(n, md5, st, bpm, len, played)| {
                    let mut d = serde_json::json!({"difficulty_name": n, "md5": md5, "osu_sha256": format!("{:064x}", i), "audio_file": "a.mp3",
                        "background_file": "", "length_ms": len, "bpm": bpm, "star_rating": st});
                    if let Some(p) = played {
                        d["last_played_ms"] = (NOW - p * DAY).into();
                    }
                    d
                })
                .collect();
            serde_json::json!({"online_id": i + 1, "title": t, "artist": a, "creator": c, "date_added_ms": NOW - added * DAY, "files": {}, "difficulties": diffs})
        })
        .collect();
    let index = serde_json::json!({"schema": 1, "files_root": dir.join("files"), "collections": collections, "sets": sets_json});
    let p = dir.join("index.json");
    std::fs::write(&p, index.to_string()).unwrap();
    Arc::new(Library::open(Some(&p), &dir.join("songs")).unwrap())
}

fn sets() -> Vec<S> {
    vec![
        ("Charlie", "Zed", "mapperA", 0, vec![("Easy", "c1", 1.5, 120.0, 90_000.0, None), ("Hard", "c2", 4.0, 120.0, 90_000.0, None)]),
        ("Alpha", "Yan", "mapperB", 3, vec![("Normal", "a1", 2.5, 200.0, 60_000.0, Some(1)), ("Expert", "a2", 6.2, 200.0, 60_000.0, Some(1))]),
        ("Bravo", "Yu", "mapperA", 40, vec![("Only", "b1", 3.3, 150.0, 400_000.0, Some(20))]),
        ("9lives", "Xu", "mapperC", 400, vec![("Solo", "n1", 0.4, 55.0, 700_000.0, None)]),
    ]
}

fn rows(m: &Menu) -> Vec<String> {
    m.list_rows().iter().map(|r: &ListRow| format!("{}{}{}", if r.header { "#" } else { "" }, r.title, if r.open { "+" } else { "" })).collect()
}

#[test]
fn artist_groups_start_collapsed_with_the_selected_header_highlighted() {
    let tmp = tempfile::tempdir().unwrap();
    let l = lib(tmp.path(), &sets(), serde_json::json!([]));
    let mut m = Menu::new(Arc::clone(&l));
    m.set_now_ms(NOW);
    m.set_group(GroupMode::Artist);
    // Artists Xu, Yan, Yu, Zed -> X, Y, Z. The selection (Title order: 9lives first) is in X.
    assert_eq!(rows(&m), ["#X", "#Y", "#Z"]);
    assert!(m.list_rows()[0].cursor);
    m.handle(Event::Key(Key::Right));
    assert_eq!(rows(&m), ["#X+", "9lives", "#Y", "#Z"]);
    m.handle(Event::Key(Key::Down));
    assert_eq!(m.result_counts().0, 4);

    // Down from the set lands on the next header; the cursor is there, the selection stays.
    m.handle(Event::Key(Key::Down));
    assert!(m.list_rows()[2].cursor);
    assert_eq!(m.selection().map(|d| d.set.0), Some(3));
    // Enter opens it and closes X (one group open at a time).
    m.handle(Event::Key(Key::Enter));
    assert_eq!(rows(&m), ["#X", "#Y+", "Alpha", "Bravo", "#Z"]);
    // Enter again closes it.
    m.handle(Event::Key(Key::Enter));
    assert_eq!(rows(&m), ["#X", "#Y", "#Z"]);
    // Right opens, Left closes.
    m.handle(Event::Key(Key::Right));
    assert_eq!(rows(&m)[1], "#Y+");
    m.handle(Event::Key(Key::Left));
    assert_eq!(rows(&m)[1], "#Y");
    m.handle(Event::Key(Key::Right));
    // Down goes into the group and selects its first set; Enter then plays.
    let acts = m.handle(Event::Key(Key::Down));
    assert!(matches!(acts.as_slice(), [Action::SelectionChanged(s)] if s.set_changed));
    assert!(!m.list_rows().iter().any(|r| r.cursor));
    let acts = m.handle(Event::Key(Key::Enter));
    assert!(matches!(acts.as_slice(), [Action::Play(_)]));
}

#[test]
fn clicking_a_header_opens_it() {
    let tmp = tempfile::tempdir().unwrap();
    let l = lib(tmp.path(), &sets(), serde_json::json!([]));
    let mut m = Menu::new(Arc::clone(&l));
    m.set_group(GroupMode::Artist);
    m.handle(Event::Resized { width: 1920, height: 1080 });
    // The second row is the header "Y"; click it where it is drawn.
    let [x, y] = m.list_hit_point(1, None).unwrap();
    m.handle(Event::Click { x, y });
    assert_eq!(rows(&m), ["#X", "#Y+", "Alpha", "Bravo", "#Z"]);
}

#[test]
fn difficulty_groups_individual_maps_and_other_headers_keep_their_names() {
    let tmp = tempfile::tempdir().unwrap();
    let l = lib(tmp.path(), &sets(), serde_json::json!([]));
    let mut m = Menu::new(Arc::clone(&l));
    m.set_now_ms(NOW);
    let headers = |m: &Menu| -> Vec<String> { m.list_rows().into_iter().filter(|r| r.header).map(|r| r.title).collect() };
    m.set_group(GroupMode::Difficulty);
    assert_eq!(headers(&m), ["0 Stars", "1 Star", "2 Stars", "3 Stars", "4 Stars", "6 Stars"]);
    m.set_group(GroupMode::Bpm);
    assert_eq!(headers(&m), ["Under 60 BPM", "120 - 130 BPM", "150 - 160 BPM", "200 - 210 BPM"]);
    m.set_group(GroupMode::Length);
    assert_eq!(headers(&m), ["1 minute or less", "2 minutes or less", "10 minutes or less", "Over 10 minutes"]);
    m.set_group(GroupMode::Title);
    assert_eq!(headers(&m), ["0-9", "A", "B", "C"]);
    m.set_group(GroupMode::DateAdded);
    assert_eq!(headers(&m), ["Today", "Last week", "1 month ago", "Over 5 months ago"]);
}

#[test]
fn collections_group_and_not_in_collection() {
    let tmp = tempfile::tempdir().unwrap();
    let colls = serde_json::json!([{"name": "Practice", "md5s": ["c2", "b1"]}, {"name": "Farm", "md5s": ["a1"]}, {"name": "Gone", "md5s": ["zzz"]}]);
    let l = lib(tmp.path(), &sets(), colls);
    let mut m = Menu::new(Arc::clone(&l));
    m.set_group(GroupMode::Collections);
    let headers: Vec<String> = m.list_rows().into_iter().filter(|r| r.header).map(|r| r.title).collect();
    // The empty collection "Gone" has no header; sets with no collection come last.
    assert_eq!(headers, ["Practice", "Farm", "Not in collection"]);
    assert_eq!(m.result_counts().0, 4);
}

/// The app passes its merged collection list in (lazer's with stable's merged in by name, its own
/// creations, renames and deletions over them): the grouping shows that list, not the library's own
/// collections - a stable-only collection appears, a lazer one that gained maps holds them, a deleted
/// one is absent - and a later update of the list is reflected at once.
#[test]
fn a_merged_collection_list_passed_in_replaces_the_librarys_own() {
    let tmp = tempfile::tempdir().unwrap();
    // The library's own list: "LazerColl" holds only c2, plus a collection the merged list deleted.
    let index_colls = serde_json::json!([{"name": "LazerColl", "md5s": ["c2"]}, {"name": "DeletedColl", "md5s": ["a1"]}]);
    let l = lib(tmp.path(), &sets(), index_colls);
    let coll = |name: &str, md5s: &[&str]| Collection { id: format!("id-{name}"), name: name.to_string(), md5s: md5s.iter().map(|s| s.to_string()).collect() };
    // The merged list: "LazerColl" gained b1 from stable's same-named collection, "StableOnly" is
    // stable's alone, and "DeletedColl" is gone (deleted in the app's own file).
    let merged = vec![coll("LazerColl", &["c2", "b1"]), coll("StableOnly", &["a1"])];
    let mut m = Menu::new_prepared(Arc::clone(&l), PreparedModel::new_with_collections(&l, &merged));
    m.set_group(GroupMode::Collections);
    let headers = |m: &Menu| -> Vec<String> { m.list_rows().into_iter().filter(|r| r.header).map(|r| r.title).collect() };
    // Charlie (c2) and Bravo (b1, gained from stable) sit in "LazerColl", Alpha (a1) in the
    // stable-only collection, 9lives in none; the deleted collection has no header.
    assert_eq!(headers(&m), ["LazerColl", "StableOnly", "Not in collection"]);
    assert_eq!(m.result_counts().0, 4);

    // A later update (a collection edited behind the open menu): "StableOnly" deleted, "Later"
    // created holding 9lives. The grouping follows without rebuilding the menu.
    m.refresh_collections(&[coll("LazerColl", &["c2", "b1"]), coll("Later", &["n1"])]);
    assert_eq!(headers(&m), ["LazerColl", "Later", "Not in collection"]);
    assert_eq!(m.result_counts().0, 4);
}

#[test]
fn recently_played_groups_by_date_and_never_last() {
    let tmp = tempfile::tempdir().unwrap();
    let l = lib(tmp.path(), &sets(), serde_json::json!([]));
    let mut m = Menu::new(Arc::clone(&l));
    m.set_now_ms(NOW);
    m.set_group(GroupMode::RecentlyPlayed);
    let headers: Vec<String> = m.list_rows().into_iter().filter(|r| r.header).map(|r| r.title).collect();
    assert_eq!(headers, ["Yesterday", "Last month", "Never"]);
    // Within "Never" the order is the sort order (most recently played first, never-played together).
    assert_eq!(m.group(), GroupMode::RecentlyPlayed);
}

#[test]
fn no_grouping_has_no_headers_and_searching_keeps_working() {
    let tmp = tempfile::tempdir().unwrap();
    let l = lib(tmp.path(), &sets(), serde_json::json!([]));
    let mut m = Menu::new(Arc::clone(&l));
    m.set_group(GroupMode::Artist);
    m.handle(Event::Text("bravo".into()));
    assert_eq!(rows(&m), ["#Y+", "Bravo"]);
    m.set_group(GroupMode::None);
    assert!(m.list_rows().iter().all(|r| !r.header));
}

#[test]
fn local_ranks_and_difficulty_rows_keep_each_map_selectable() {
    use osu_menu::SortMode;
    let tmp = tempfile::tempdir().unwrap();
    let l = lib(tmp.path(), &sets(), serde_json::json!([]));
    let mut m = Menu::new(l);
    m.set_local_ranks(&[("c2".into(), "A".into()), ("c1".into(), "D".into())].into());
    m.set_group(GroupMode::Rank);
    assert_eq!(rows(&m), ["#A", "#D", "#Unplayed"]);
    m.set_group(GroupMode::None);
    m.handle(Event::Key(Key::Home));
    let hard = m.selection().unwrap();
    assert_eq!(hard.index, 1);
    m.handle(Event::Key(Key::Down));
    let easy = m.selection().unwrap();
    assert_eq!((easy.set, easy.index), (hard.set, 0));
    m.set_sort(SortMode::Stars, false);
    assert_eq!(rows(&m), ["9lives", "Charlie", "Alpha", "Bravo", "Charlie", "Alpha"]);
    assert_eq!(m.result_counts(), (4, 6));
    assert!(m.select(hard));
    m.handle(Event::Key(Key::Down));
    assert_eq!(m.selection().unwrap().index, 1);
    m.set_group(GroupMode::Difficulty);
    assert!(m.select(easy));
    assert!(rows(&m).contains(&"#1 Star+".to_owned()));
    assert!(m.select(hard));
    assert!(rows(&m).contains(&"#4 Stars+".to_owned()));
}

/// A menu made without a list (the lazer look is on) starts on the same map, follows selections, options and ratings, and the
/// list it gets later is the one a menu listed all along has.
#[test]
fn a_menu_without_a_list_gets_the_same_one_later() {
    use osu_menu::SortMode;
    let tmp = tempfile::tempdir().unwrap();
    let l = lib(tmp.path(), &sets(), serde_json::json!([]));
    let colls = [Collection { id: "p".into(), name: "Practice".into(), md5s: vec!["c2".into(), "b1".into()] }];
    let mut late = Menu::new_prepared(Arc::clone(&l), PreparedModel::unlisted(&l));
    let mut full = Menu::new_prepared(Arc::clone(&l), PreparedModel::new_with_collections(&l, &colls));
    assert_eq!(late.selection(), full.selection(), "the first selection");
    let hard = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 1 };
    let stars = [osu_library::StarUpdate { at: hard, md5: "c2".into(), stars: 7.5 }];
    for m in [&mut late, &mut full] {
        m.set_now_ms(NOW);
        assert!(!m.select(osu_library::DifficultyRef { set: osu_library::SetId(9), index: 0 }) && !m.select(osu_library::DifficultyRef { index: 5, ..hard }));
        assert!(m.select(hard));
        let options = osu_menu::PlayOptions { hidden: true, speed: 1.25, ..Default::default() };
        m.set_options(options);
        assert_eq!(m.apply_stars(&stars), 1);
        // the lazer look runs the list's clock when the mods overlay opens
        for _ in 0..8 {
            assert!(m.update(0.25).is_empty());
        }
        m.refresh_collections(&colls);
    }
    assert!(late.list_rows().is_empty() && late.result_counts() == (0, 0));
    // a library swap keeps it without a list, on the same map
    late.replace_library_with(Arc::clone(&l), PreparedModel::unlisted(&l));
    assert_eq!(late.selection(), Some(hard));
    assert!(late.update(0.0).is_empty());
    assert!(late.ensure_listed(|_| colls.to_vec()));
    assert!(!late.ensure_listed(|_| panic!("a listed menu reads no collections")));
    // the app gives the new list the ratings it has seen, and both get the local ranks
    late.apply_stars(&stars);
    for m in [&mut late, &mut full] {
        m.set_local_ranks(&[("c2".into(), "A".into())].into());
        assert!(m.update(0.0).is_empty(), "no selection change is reported");
    }
    assert_eq!(late.options(), full.options());
    for group in GroupMode::ALL {
        late.set_group(group);
        full.set_group(group);
        assert_eq!(late.list_rows(), full.list_rows(), "{group:?}");
        assert_eq!((late.selection(), late.result_counts()), (Some(hard), full.result_counts()), "{group:?}");
    }
    for sort in SortMode::ALL {
        late.set_sort(sort, false);
        full.set_sort(sort, false);
        assert_eq!(late.list_rows(), full.list_rows(), "{sort:?}");
    }
    late.set_group(GroupMode::Difficulty);
    assert!(late.list_rows().iter().any(|r| r.title == "7 Stars"), "the later rating is in the list");
}
