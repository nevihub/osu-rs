//! Menu behaviour on fake libraries. No user data needed.

use osu_library::Library;
use osu_menu::{Action, Event, Key, Menu, Override, SortMode};
use osu_render::Scene;
use std::path::Path;
use std::sync::Arc;

/// A library with the given sets: (title, artist, creator, [(diff name, stars, bpm, length_ms)]).
type Diff = (&'static str, f64, f64, f64);
fn lib_from(sets: &[(String, String, String, Vec<Diff>)], dir: &Path) -> Arc<Library> {
    let sets_json: Vec<_> = sets
        .iter()
        .enumerate()
        .map(|(i, (t, a, c, ds))| {
            let diffs: Vec<_> = ds
                .iter()
                .map(|(n, st, bpm, len)| {
                    serde_json::json!({"difficulty_name": n, "md5": "m", "osu_sha256": format!("{:064x}", i), "audio_file": "a.mp3",
                        "background_file": "", "length_ms": len, "bpm": bpm, "star_rating": st})
                })
                .collect();
            serde_json::json!({"online_id": i + 1, "title": t, "artist": a, "creator": c, "files": {}, "difficulties": diffs})
        })
        .collect();
    let index = serde_json::json!({"schema": 1, "files_root": dir.join("files"), "set_count": sets.len(), "difficulty_count": 0, "sets": sets_json});
    let p = dir.join("index.json");
    std::fs::write(&p, index.to_string()).unwrap();
    Arc::new(Library::open(Some(&p), &dir.join("songs")).unwrap())
}

fn small(dir: &Path) -> Arc<Library> {
    let s = |x: &str| x.to_string();
    lib_from(
        &[
            (s("Charlie"), s("Zed"), s("mapperA"), vec![("Easy", 1.5, 120.0, 90_000.0), ("Hard", 4.0, 120.0, 90_000.0), ("Insane", 5.5, 120.0, 90_000.0)]),
            (s("Alpha"), s("Yan"), s("mapperB"), vec![("Normal", 2.5, 200.0, 60_000.0), ("Expert", 6.2, 200.0, 60_000.0)]),
            (s("Bravo"), s("Xu"), s("mapperA"), vec![("Only", 3.3, 150.0, 120_000.0)]),
        ],
        dir,
    )
}

fn type_q(m: &mut Menu, q: &str) {
    m.handle(Event::Text(q.to_string()));
}

fn sel_title(m: &Menu, lib: &Library) -> String {
    lib.difficulty(m.selection().unwrap()).unwrap().0.title.to_string()
}

#[test]
fn keyboard_moves_through_sets_and_difficulties() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = small(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    // title sort: Alpha, Bravo, Charlie
    assert_eq!(sel_title(&m, &lib), "Alpha");
    let acts = m.handle(Event::Key(Key::Down));
    assert_eq!(sel_title(&m, &lib), "Bravo");
    assert!(matches!(acts.as_slice(), [Action::SelectionChanged(s)] if s.set_changed));
    m.handle(Event::Key(Key::Down));
    assert_eq!(sel_title(&m, &lib), "Charlie");
    // nearest star rating is kept: Bravo 3.3 -> Charlie's Hard (4.0) is nearest
    let d = m.selection().unwrap();
    assert_eq!(lib.difficulty(d).unwrap().1.name, "Hard");
    // end of list: Down does nothing
    assert!(m.handle(Event::Key(Key::Down)).is_empty());
    // left/right move inside the set and report set_changed = false
    let acts = m.handle(Event::Key(Key::Right));
    assert_eq!(lib.difficulty(m.selection().unwrap()).unwrap().1.name, "Insane");
    assert!(matches!(acts.as_slice(), [Action::SelectionChanged(s)] if !s.set_changed));
    assert!(m.handle(Event::Key(Key::Right)).is_empty());
    m.handle(Event::Key(Key::Left));
    m.handle(Event::Key(Key::Left));
    assert_eq!(lib.difficulty(m.selection().unwrap()).unwrap().1.name, "Easy");
    assert!(m.handle(Event::Key(Key::Left)).is_empty());
    m.handle(Event::Key(Key::Home));
    assert_eq!(sel_title(&m, &lib), "Alpha");
    m.handle(Event::Key(Key::End));
    assert_eq!(sel_title(&m, &lib), "Charlie");
    m.handle(Event::Key(Key::PageUp));
    assert_eq!(sel_title(&m, &lib), "Alpha");
}

#[test]
fn escape_clears_then_quits_and_enter_plays_with_options() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = small(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    type_q(&mut m, "bravo");
    assert_eq!(m.result_counts(), (1, 1));
    assert!(m.handle(Event::Key(Key::Escape)).is_empty());
    assert_eq!(m.query(), "");
    assert!(matches!(m.handle(Event::Key(Key::Escape)).as_slice(), [Action::Quit]));
    // options: speed 1.25 (F12), HR, HD, AR 9.3 override
    for _ in 0..5 {
        m.handle(Event::Key(Key::F(12)));
    }
    m.handle(Event::Key(Key::F(4)));
    m.handle(Event::Key(Key::F(5)));
    assert_eq!(m.options().speed, 1.25);
    assert!(m.options().hard_rock && !m.options().easy && m.options().hidden);
    for _ in 0..43 {
        m.handle(Event::Key(Key::F(8))); // from the default base 5.0 (no .osu in the fake library)
    }
    assert_eq!(m.options().ar, Some(9.3));
    m.handle(Event::Key(Key::F(6)));
    m.handle(Event::Key(Key::F(8)));
    assert_eq!(m.options().cs, Some(5.1));
    m.handle(Event::Key(Key::F(9)));
    assert_eq!(m.options().cs, None);
    let sel = m.selection().unwrap();
    let acts = m.handle(Event::Key(Key::Enter));
    match acts.as_slice() {
        [Action::Play(p)] => {
            assert_eq!(p.difficulty, sel);
            assert_eq!(p.options.speed, 1.25);
            assert_eq!(p.options.ar, Some(9.3));
            // an override turned Hard Rock off
            assert!(!p.options.hard_rock && p.options.hidden);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(m.options().get(Override::Ar), Some(9.3));
}

#[test]
fn search_filters_at_once_and_keeps_or_moves_selection() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = small(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    type_q(&mut m, "mappera");
    assert_eq!(m.result_counts(), (2, 4));
    type_q(&mut m, " hard");
    assert_eq!(m.result_counts(), (1, 1));
    assert_eq!(sel_title(&m, &lib), "Charlie");
    m.handle(Event::Key(Key::Delete));
    type_q(&mut m, "stars>5");
    assert_eq!(m.result_counts(), (2, 2));
    m.handle(Event::Key(Key::Delete));
    type_q(&mut m, "bpm=200 artist=yan");
    assert_eq!(m.result_counts(), (1, 2));
    m.handle(Event::Key(Key::Delete));
    type_q(&mut m, "length>1:45");
    assert_eq!(m.result_counts(), (1, 1));
    m.handle(Event::Key(Key::Delete));
    type_q(&mut m, "nothing like this");
    assert_eq!(m.result_counts(), (0, 0));
    assert!(m.selection().is_none());
    assert!(m.handle(Event::Key(Key::Enter)).is_empty());
    m.handle(Event::Key(Key::Delete));
    assert_eq!(m.result_counts(), (3, 6));
    type_q(&mut m, "status=ranked alpha");
    assert_eq!(m.result_counts(), (1, 2));
}

#[test]
fn sort_modes_order_sets() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = small(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    let first = |m: &mut Menu, mode, rev| {
        m.set_sort(mode, rev);
        m.handle(Event::Key(Key::Home));
        sel_title(m, &lib)
    };
    assert_eq!(first(&mut m, SortMode::Title, false), "Alpha");
    assert_eq!(first(&mut m, SortMode::Title, true), "Charlie");
    assert_eq!(first(&mut m, SortMode::Artist, false), "Bravo"); // Xu
    assert_eq!(first(&mut m, SortMode::Stars, false), "Charlie"); // Easy, 1.5
    assert_eq!(first(&mut m, SortMode::Stars, true), "Alpha"); // max 6.2
    assert_eq!(first(&mut m, SortMode::Length, false), "Alpha"); // 60 s
    assert_eq!(first(&mut m, SortMode::Bpm, false), "Charlie"); // 120
    assert_eq!(first(&mut m, SortMode::SetId, false), "Bravo"); // id 3
    assert_eq!(first(&mut m, SortMode::Creator, false), "Bravo"); // mapperA, tie broken by title
}

#[test]
fn tab_cycles_sort() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = small(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    m.handle(Event::Key(Key::Tab));
    assert_eq!(m.sort(), SortMode::Artist);
}

fn big(n: usize, dir: &Path) -> Arc<Library> {
    let sets: Vec<_> = (0..n)
        .map(|i| (format!("Song {i:05}"), format!("Artist {}", i % 97), format!("map{}", i % 31), vec![("A", 1.0 + (i % 7) as f64, 150.0, 100_000.0), ("B", 3.0 + (i % 5) as f64, 150.0, 100_000.0)]))
        .collect();
    lib_from(&sets, dir)
}

#[test]
fn fourteen_thousand_difficulties_build_only_visible_rows() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = big(7000, tmp.path());
    assert_eq!(lib.sets().iter().map(|s| s.difficulties.len()).sum::<usize>(), 14_000);
    let mut m = Menu::new(Arc::clone(&lib));
    let mut scene = Scene::new();
    for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440)] {
        for step in 0..5 {
            m.handle(Event::Key(Key::PageDown));
            m.handle(Event::Wheel(-4.0 * step as f32));
            m.update(0.016);
            scene.clear();
            m.build(&mut scene, w, h);
            let rows = m.stats().rows_built;
            // at most ~ list height / smallest row, plus the rows fading at the edges
            assert!(rows > 0 && rows <= 40, "{rows} rows at {w}x{h}");
            assert!(scene.len() < 40 * 14 + 100, "{} shapes", scene.len());
        }
    }
}

#[test]
fn scroll_limits_and_smoothing() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = big(500, tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    m.handle(Event::Wheel(1000.0)); // up past the top
    assert_eq!(m.scroll_target(), 0.0);
    m.handle(Event::Wheel(-1.0e6)); // down past the end
    let end = m.scroll_target();
    assert!(end > 0.0);
    m.handle(Event::Wheel(-5.0));
    assert_eq!(m.scroll_target(), end);
    // smooth: after one short step it has moved but not arrived; the scroll eases at exp(-8 dt), so the longest
    // possible scroll has arrived after a few seconds
    m.update(0.016);
    assert!(m.scroll() > 0.0 && m.scroll() < end);
    for _ in 0..300 {
        m.update(0.016);
    }
    assert_eq!(m.scroll(), end);
    // a different frame rate reaches the same place
    m.handle(Event::Wheel(1.0e6));
    for _ in 0..150 {
        m.update(0.033);
    }
    assert_eq!(m.scroll(), 0.0);
    // keyboard to the end keeps the selected row reachable
    m.handle(Event::Key(Key::End));
    for _ in 0..300 {
        m.update(0.016);
    }
    assert!(m.scroll() <= m.scroll_target() + 0.01 && m.scroll() > 0.0);
}

#[test]
fn clicks_select_and_play() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = small(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    let mut scene = Scene::new();
    m.build(&mut scene, 1280, 720);
    // Alpha is open (2 difficulties, no row of its own); Bravo is the closed set below them.
    let [x, y] = m.list_hit_point(1, None).unwrap();
    let acts = m.handle(Event::Click { x, y });
    assert_eq!(sel_title(&m, &lib), "Bravo");
    assert!(matches!(acts.as_slice(), [Action::SelectionChanged(_)]));
    // A click left of a panel's bent edge hits nothing.
    assert!(m.handle(Event::Click { x: 5.0, y }).is_empty());
    // click the open set's only difficulty row: it is already selected, so the click plays
    m.build(&mut scene, 1280, 720);
    let [x, y] = m.list_hit_point(1, Some(0)).unwrap();
    let acts = m.handle(Event::Click { x, y });
    assert!(matches!(acts.as_slice(), [Action::Play(_)]), "{acts:?}");
}

#[test]
fn undrawable_titles_are_replaced_not_dropped() {
    let tmp = tempfile::tempdir().unwrap();
    let s = |x: &str| x.to_string();
    let lib = lib_from(&[(s("\u{30d1}\u{30ea}x"), s("Ａｒｔ"), s("m"), vec![("d", 3.0, 100.0, 1000.0)])], tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    let mut scene = Scene::new();
    m.build(&mut scene, 1280, 720); // must not panic; the text is cleaned in the painter
    assert!(m.stats().rows_built >= 1);
}

#[test]
fn resize_keeps_things_inside() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = big(300, tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    m.handle(Event::Key(Key::End));
    for _ in 0..40 {
        m.update(0.016);
    }
    m.handle(Event::Resized { width: 2560, height: 1440 });
    let mut scene = Scene::new();
    m.build(&mut scene, 2560, 1440);
    assert!(m.scroll() >= 0.0);
}

#[test]
fn ar_filter_reads_headers_in_the_background() {
    let tmp = tempfile::tempdir().unwrap();
    let s = |x: &str| x.to_string();
    let lib = lib_from(
        &[
            (s("Low"), s("a"), s("m"), vec![("d", 3.0, 100.0, 1000.0)]),
            (s("High"), s("a"), s("m"), vec![("d", 3.0, 100.0, 1000.0)]),
        ],
        tmp.path(),
    );
    for (i, ar) in [(0usize, 5), (1, 9)] {
        let h = format!("{:064x}", i);
        let p = tmp.path().join("files").join(&h[0..1]).join(&h[0..2]);
        std::fs::create_dir_all(&p).unwrap();
        std::fs::write(p.join(&h), format!("[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:{ar}\n")).unwrap();
    }
    let mut m = Menu::new(Arc::clone(&lib));
    type_q(&mut m, "ar>=9");
    assert_eq!(m.result_counts(), (0, 0));
    assert_eq!(m.scanning(), 2);
    for _ in 0..5 {
        m.update(0.016);
    }
    assert_eq!(m.scanning(), 0);
    assert_eq!(m.result_counts(), (1, 1));
    assert_eq!(sel_title(&m, &lib), "High");
}

/// 16:10, 4:3 and 21:9 windows build the same scene as 16:9 (same shapes, one height-based scale), with and without
/// the mods screen. The positions themselves are checked in `geo.rs` and `overlay.rs` tests (a `Scene` can not be
/// read back from outside the renderer crate).
#[test]
fn other_aspect_ratios_build_the_same_content() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = small(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    let mut scene = Scene::new();
    for overlay in [false, true] {
        if overlay {
            m.handle(Event::Key(Key::F(1)));
        }
        let mut counts = Vec::new();
        for (w, h) in [(1920, 1080), (1920, 1200), (1280, 800), (2560, 1600), (1024, 768), (2560, 1080)] {
            for _ in 0..30 {
                m.update(0.05);
            }
            scene.clear();
            m.build(&mut scene, w, h);
            counts.push((w, h, scene.len()));
        }
        let base = counts[0].2 as f32;
        for (w, h, n) in &counts {
            assert!((*n as f32 - base).abs() <= base * 0.25 + 12.0, "overlay {overlay}: {w}x{h} builds {n} shapes, 1080p {base}");
        }
    }
}

/// Sets with a distinct md5 per difficulty, in a library of their own folder.
fn md5_lib(titles: &[&str], dir: &Path) -> Arc<Library> {
    let sets: Vec<_> = titles
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let diffs: Vec<_> = ["Easy", "Hard"]
                .iter()
                .enumerate()
                .map(|(k, n)| {
                    serde_json::json!({"difficulty_name": n, "md5": format!("{t}-{n}"), "osu_sha256": format!("{:064x}", i * 2 + k), "audio_file": "a.mp3",
                        "background_file": "", "length_ms": 1000.0, "bpm": 120.0, "star_rating": 2.0 + k as f64 * 2.0})
                })
                .collect();
            serde_json::json!({"online_id": null, "title": t, "artist": "A", "creator": "C", "files": {}, "difficulties": diffs})
        })
        .collect();
    let index = serde_json::json!({"schema": 1, "files_root": dir.join("files"), "set_count": sets.len(), "difficulty_count": 0, "sets": sets});
    let p = dir.join("index.json");
    std::fs::write(&p, index.to_string()).unwrap();
    Arc::new(Library::open(Some(&p), &dir.join("songs")).unwrap())
}

#[test]
fn replace_library_keeps_selection_by_md5_search_and_options() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let old = md5_lib(&["Bravo", "Delta"], a.path());
    let new = md5_lib(&["Alpha", "Bravo", "Charlie", "Delta"], b.path());
    let mut m = Menu::new(Arc::clone(&old));
    m.handle(Event::Key(Key::Down));
    m.handle(Event::Key(Key::Right));
    let was = old.difficulty(m.selection().unwrap()).unwrap();
    assert_eq!((was.0.title.as_str(), was.1.name.as_str()), ("Delta", "Hard"));
    m.replace_library(Arc::clone(&new));
    let now = new.difficulty(m.selection().unwrap()).unwrap();
    assert_eq!((now.0.title.as_str(), now.1.name.as_str()), ("Delta", "Hard"));
    // The new sets are listed, and the selection number moved, which the app is told about.
    let acts = m.update(0.016);
    assert!(acts.iter().any(|a| matches!(a, Action::SelectionChanged(_))), "{acts:?}");
    assert_eq!(m.list_rows().len(), 4);
    // A search stays on after the swap.
    let mut m2 = Menu::new(Arc::clone(&old));
    type_q(&mut m2, "bravo");
    m2.replace_library(Arc::clone(&new));
    assert_eq!(m2.list_rows().len(), 1);
    assert_eq!(new.difficulty(m2.selection().unwrap()).unwrap().0.title, "Bravo");
}

#[test]
fn scan_note_is_drawn_only_when_set() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = small(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    let mut scene = Scene::new();
    m.build(&mut scene, 1920, 1080);
    let plain = scene.len();
    m.set_scan_note(osu_menu::scan_line(10, 100, false));
    scene.clear();
    m.build(&mut scene, 1920, 1080);
    assert!(scene.len() > plain, "the line adds shapes");
    m.set_scan_note(osu_menu::scan_line(100, 100, true));
    scene.clear();
    m.build(&mut scene, 1920, 1080);
    assert_eq!(scene.len(), plain);
}

/// As in osu!: F2 picks a random set, F3 opens the beatmap options and Esc closes them.
#[test]
fn f2_random_and_f3_beatmap_options() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = small(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    let mut seen = std::collections::HashSet::new();
    for _ in 0..40 {
        m.handle(Event::Key(Key::F(2)));
        seen.insert(m.selection());
    }
    assert!(seen.len() > 1, "F2 moves to other sets");
    assert!(!m.bm_menu_open());
    m.handle(Event::Key(Key::F(3)));
    assert!(m.bm_menu_open());
    assert!(m.handle(Event::Key(Key::Escape)).is_empty(), "Esc closes the options, not the menu");
    assert!(!m.bm_menu_open());
    let speed = m.options().speed;
    m.handle(Event::Key(Key::F(12)));
    assert!(m.options().speed > speed, "F12 speeds up");
}

#[test]
fn stars_that_arrive_later_reach_filter_and_sort() {
    use osu_library::{DifficultyRef, SetId, StarUpdate};
    let tmp = tempfile::tempdir().unwrap();
    // Star ratings are null in the index, as for a stable map that has not been rated yet.
    let mut sets = Vec::new();
    for (i, t) in ["Alpha", "Bravo"].iter().enumerate() {
        let diffs: Vec<_> = ["Easy", "Hard"]
            .iter()
            .map(|n| {
                serde_json::json!({"difficulty_name": n, "md5": format!("m{i}{n}"), "osu_sha256": format!("{:064x}", i), "audio_file": "a.mp3",
                "background_file": "", "length_ms": 1000.0, "bpm": 120.0, "star_rating": null})
            })
            .collect();
        sets.push(serde_json::json!({"online_id": i + 1, "title": t, "artist": "A", "creator": "C", "files": {}, "difficulties": diffs}));
    }
    let index = serde_json::json!({"schema": 1, "files_root": tmp.path().join("files"), "set_count": 2, "difficulty_count": 0, "sets": sets});
    let p = tmp.path().join("index.json");
    std::fs::write(&p, index.to_string()).unwrap();
    let lib = Arc::new(Library::open(Some(&p), &tmp.path().join("songs")).unwrap());
    let mut m = Menu::new(Arc::clone(&lib));
    type_q(&mut m, "stars>5");
    assert_eq!(m.result_counts(), (0, 0));
    let up = |set: usize, index: usize, md5: &str, stars: f64| StarUpdate { at: DifficultyRef { set: SetId(set), index }, md5: md5.to_string(), stars };
    let n = m.apply_stars(&[up(1, 1, "m1Hard", 6.5), up(0, 0, "m0Easy", 2.0), up(0, 1, "wrong", 9.0)]);
    assert_eq!(n, 2, "an update with another md5 is skipped");
    m.update(0.25);
    assert_eq!(m.result_counts(), (0, 0), "the list is sorted again after about a second");
    for _ in 0..4 {
        m.update(0.25);
    }
    assert_eq!(m.result_counts(), (1, 1));
}

#[test]
fn beatmap_options_are_modal_and_have_no_way_to_clear_scores() {
    let tmp = tempfile::tempdir().unwrap();
    let mut m = Menu::new(small(tmp.path()));
    m.handle(Event::Resized { width: 1920, height: 1080 });
    m.handle(Event::Text("alpha".into()));
    let [x, y] = m.list_hit_point(0, Some(0)).unwrap();
    assert!(m.handle(Event::RightClick { x, y }).is_empty());
    assert!(m.bm_menu_open());
    assert!(m.handle(Event::Key(Key::Enter)).is_empty());
    m.handle(Event::Click { x: 1800.0, y: 1000.0 });
    assert!(m.bm_menu_open());
    assert!(m.handle(Event::Click { x: 960.0, y: 615.0 }).is_empty());
    assert!(m.bm_menu_open());
    m.handle(Event::Key(Key::Escape));
    assert!(!m.bm_menu_open());
    m.handle(Event::Key(Key::F(3)));
    assert!(m.handle(Event::Text("4".into())).is_empty(), "the greyed Clear local scores does nothing");
    assert!(m.bm_menu_open());
    m.handle(Event::Key(Key::Escape));
    assert_eq!(m.query(), "alpha");
    m.handle(Event::Key(Key::F(3)));
    m.handle(Event::Text("3".into()));
    assert_eq!(m.query(), "");
    m.handle(Event::Key(Key::F(3)));
    m.handle(Event::Text("5".into()));
    assert!(m.overlay_open(), "the fifth of six buttons is Mods");
}

#[test]
fn beatmap_options_edit_collection_membership_without_changing_search() {
    let tmp = tempfile::tempdir().unwrap();
    let mut m = Menu::new(small(tmp.path()));
    m.handle(Event::Resized { width: 1920, height: 1080 });
    m.handle(Event::Key(Key::F(3)));
    assert_eq!(m.handle(Event::Text("1".into())), [Action::ManageCollections(m.selection().unwrap())]);
    m.manage_collections("abc".into(), vec![]);
    m.handle(Event::Text("Practice".into()));
    let actions = m.handle(Event::Key(Key::Enter));
    let [Action::SaveCollection(created)] = actions.as_slice() else { panic!("{actions:?}") };
    assert_eq!(created.name, "Practice");
    assert_eq!(created.md5s, ["abc"]);
    assert_eq!(m.query(), "");
    m.manage_collections("abc".into(), vec![created.clone()]);
    let actions = m.handle(Event::Click { x: 960.0, y: 440.0 });
    let [Action::SaveCollection(removed)] = actions.as_slice() else { panic!("{actions:?}") };
    assert_eq!(removed.id, created.id);
    assert!(removed.md5s.is_empty());
}

#[test]
fn dropdown_hit_boxes_follow_the_captured_order() {
    use osu_menu::GroupMode;
    let tmp = tempfile::tempdir().unwrap();
    let mut m = Menu::new(small(tmp.path()));
    m.handle(Event::Resized { width: 1920, height: 1080 });
    for (i, expected) in [
        GroupMode::None, GroupMode::Artist, GroupMode::Bpm, GroupMode::Creator, GroupMode::DateAdded,
        GroupMode::Difficulty, GroupMode::Length, GroupMode::Mode, GroupMode::Rank, GroupMode::Title,
        GroupMode::Collections, GroupMode::RecentlyPlayed,
    ].into_iter().enumerate() {
        m.handle(Event::Click { x: 1300.0, y: 50.0 });
        m.handle(Event::Click { x: 1300.0, y: 96.0 + 36.9 * i as f32 });
        assert_eq!(m.group(), expected);
    }
    for (i, expected) in [
        SortMode::Artist, SortMode::Bpm, SortMode::Creator, SortMode::SetId, SortMode::Stars, SortMode::Length,
        SortMode::Rank, SortMode::Title,
    ].into_iter().enumerate() {
        m.handle(Event::Click { x: 1800.0, y: 50.0 });
        m.handle(Event::Click { x: 1800.0, y: 96.0 + 36.9 * i as f32 });
        assert_eq!(m.sort(), expected);
        assert_eq!(m.group(), GroupMode::None);
    }
}
