//! The one-pass search scan gives the same list as a plain per-row check, and a prepared model swaps in like a fresh one.

use osu_library::Library;
use osu_menu::{Menu, PreparedModel, SortMode};
use std::sync::Arc;

const WORDS: [&str; 12] = ["Love", "live", "SUN", "Shine", "ark", "Zed", "map", "Ünï", "x", "Hard", "easy", "テスト"];

fn lib(dir: &std::path::Path) -> Arc<Library> {
    let sets: Vec<_> = (0..150usize)
        .map(|i| {
            let pick = |k: usize| WORDS[(i * 7 + k * 3) % WORDS.len()];
            let diffs: Vec<_> = (0..1 + i % 4)
                .map(|d| {
                    // One empty difficulty name now and then.
                    let name = if i % 17 == 0 && d == 0 { String::new() } else { format!("{} {}", pick(d + 5), d) };
                    serde_json::json!({"difficulty_name": name, "md5": format!("m{i}-{d}"), "osu_sha256": format!("{:064x}", i * 10 + d),
                        "audio_file": "a.mp3", "background_file": "", "length_ms": 1000.0, "bpm": 100.0 + d as f64, "star_rating": 1.0 + d as f64})
                })
                .collect();
            serde_json::json!({"online_id": i + 1, "title": format!("{} {}", pick(0), pick(1)), "artist": pick(2), "creator": pick(4),
                "files": {}, "difficulties": diffs})
        })
        .collect();
    let index = serde_json::json!({"schema": 1, "files_root": dir.join("files"), "set_count": sets.len(), "difficulty_count": 0, "sets": sets});
    let p = dir.join("index.json");
    std::fs::write(&p, index.to_string()).unwrap();
    Arc::new(Library::open(Some(&p), &dir.join("songs")).unwrap())
}

/// (sets, difficulties) listed by a plain check: every word in the set's text or in the difficulty's name.
fn naive(lib: &Library, query: &str) -> (usize, usize) {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let (mut s, mut d) = (0, 0);
    for set in lib.sets() {
        let hay = format!("{}\n{}\n{}", set.title, set.artist, set.creator).to_lowercase();
        let n = set
            .difficulties
            .iter()
            .filter(|df| words.iter().all(|w| hay.contains(w.as_str()) || df.name.to_lowercase().contains(w.as_str())))
            .count();
        if n > 0 {
            s += 1;
            d += n;
        }
    }
    (s, d)
}

#[test]
fn the_scan_lists_what_a_per_row_check_lists() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = lib(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    let mut queries = vec![String::new()];
    for a in WORDS {
        queries.push(a.to_string());
        for b in WORDS {
            queries.push(format!("{a} {b}"));
        }
    }
    queries.push("lo".into());
    queries.push("love live sun".into());
    for q in &queries {
        m.set_query(q);
        assert_eq!(m.result_counts(), naive(&lib, q), "query {q:?}");
    }
    // Sort reversed, then typed again: the cached order is not damaged by a reversed walk.
    m.set_sort(SortMode::Artist, true);
    m.set_query("love");
    let rev = m.result_counts();
    m.set_sort(SortMode::Artist, false);
    assert_eq!(m.result_counts(), rev);
    assert_eq!(rev, naive(&lib, "love"));
}

/// Quoted queries (isolated phrase, full field) listed by a plain per-row check over the parsed criteria.
fn naive_criteria(lib: &Library, query: &str) -> (usize, usize) {
    let crit = osu_menu::filter::parse(query);
    let (mut s, mut d) = (0, 0);
    for set in lib.sets() {
        let (title, artist, creator) = (set.title.to_lowercase(), set.artist.to_lowercase(), set.creator.to_lowercase());
        let hay = format!("{title}\n{artist}\n{creator}\n");
        let n = set
            .difficulties
            .iter()
            .filter(|df| {
                crit.terms.iter().all(|t| t.matches_set(&hay, &title, &artist, &creator) || t.matches(&df.name.to_lowercase()))
            })
            .count();
        if n > 0 {
            s += 1;
            d += n;
        }
    }
    (s, d)
}

#[test]
fn quoted_queries_list_what_a_per_row_check_lists() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = lib(tmp.path());
    let mut m = Menu::new(Arc::clone(&lib));
    // Isolated phrases need whole words; full fields need the whole field. Both go through the arena scan.
    for q in ["\"love\"", "\"lo\"", "\"sun\"", "\"love\" \"live\"", "\"love live\"", "\"sun shine\"!", "\"ark\"", "\"x\""] {
        m.set_query(q);
        assert_eq!(m.result_counts(), naive_criteria(&lib, q), "query {q:?}");
    }
}

#[test]
fn a_prepared_model_swaps_in_like_a_fresh_one() {
    let tmp = tempfile::tempdir().unwrap();
    let lib = lib(tmp.path());
    let mut a = Menu::new(Arc::clone(&lib));
    let mut b = Menu::new(Arc::clone(&lib));
    a.set_query("love");
    b.set_query("love");
    a.replace_library(Arc::clone(&lib));
    b.replace_library_with(Arc::clone(&lib), PreparedModel::new(&lib));
    assert_eq!(a.result_counts(), b.result_counts());
    assert_eq!(a.selection(), b.selection());
}
