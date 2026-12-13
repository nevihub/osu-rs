//! Synthetic large-library bench: generate N difficulties as a lazer `index.json` in a temp folder,
//! then time library open (JSON parse and binary cache), model build, search per keystroke, sort/group
//! changes, random pick and scroll+draw frames. Run:
//!   cargo run --profile fasttest -p osu-menu --example biglib_bench -- <difficulties> [reps]
//! Peak RSS: wrap with `/usr/bin/time -l <binary>` (macOS) or `time -v`.

use osu_library::Library;
use osu_menu::{Event, GroupMode, Key, Menu, PreparedModel, SortMode};
use osu_render::Scene;
use std::sync::Arc;
use std::time::Instant;

fn rng(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

const WORDS: &[&str] = &[
    "Camellia", "Blue", "Zenith", "Moonlight", "Sakura", "Dream", "Freedom", "Dive", "Night", "Planet", "Echo", "Crimson", "Harmony", "Rave",
    "Neon", "Ocean", "Tempest", "Aria", "Lost", "Chronos", "Spirit", "Wave", "Cosmic", "Fragment", "Love", "Live", "Sunshine", "Endless", "Silent",
];
const UNICODE_TITLES: &[&str] = &["夜明けの歌", "星空メモリー", "桜色シグナル", "Ünïcodé Ânthēm", "Тестовая Песня", "夜桜", "ほしぞら"];
const UNICODE_ARTISTS: &[&str] = &["いきものがかり", "P*Light", "DJ Okawari", "Крылья", "Ärtyom"];
const DIFF_NAMES: &[&str] = &["Easy", "Normal", "Hard", "Insane", "Expert", "Extra", "Another", "Hyper", "Lunatic", "Collab", "Beginner", "Oni", "4K", "7K"];

fn gen_index(dir: &std::path::Path, target_diffs: usize) -> (std::path::PathBuf, usize, usize) {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    fn pick<'a>(st: &mut u64, arr: &'a [&'a str]) -> &'a str {
        arr[(rng(st) as usize) % arr.len()]
    }
    let mut sets = Vec::new();
    let mut ndiff = 0usize;
    let mut i = 0usize;
    // Collections: 12 named collections holding random md5s (filled after sets exist).
    let mut coll_md5s: Vec<Vec<String>> = (0..12).map(|_| Vec::new()).collect();
    while ndiff < target_diffs {
        let title = format!("{} {} {}", pick(&mut state, WORDS), pick(&mut state, WORDS), rng(&mut state) % 1000);
        let artist = if rng(&mut state).is_multiple_of(9) {
            pick(&mut state, UNICODE_ARTISTS).to_string()
        } else {
            format!("{} {}", pick(&mut state, WORDS), pick(&mut state, WORDS))
        };
        let creator = format!("mapper{}", rng(&mut state) % 5000);
        let n_diffs = 1 + (rng(&mut state) % 8) as usize; // 1..=8, mean 4.5
        let base_stars = 0.5 + (rng(&mut state) % 900) as f64 / 100.0;
        let bpm = 80.0 + (rng(&mut state) % 220) as f64;
        let length = 60_000.0 + (rng(&mut state) % 540_000) as f64;
        let mut diffs = Vec::with_capacity(n_diffs);
        for d in 0..n_diffs {
            let md5 = format!("{:032x}", ((rng(&mut state) as u128) ^ ((i as u128) << 64) | (d as u128)));
            if rng(&mut state).is_multiple_of(13) {
                let c = (rng(&mut state) as usize) % 12;
                coll_md5s[c].push(md5.clone());
            }
            diffs.push(serde_json::json!({
                "difficulty_name": DIFF_NAMES[(rng(&mut state) as usize + d) % DIFF_NAMES.len()],
                "md5": md5,
                "osu_sha256": format!("{:064x}", rng(&mut state)),
                "audio_file": "audio.mp3",
                "background_file": if d == 0 { "bg.jpg" } else { "" },
                "length_ms": length + (rng(&mut state) % 30_000) as f64,
                "bpm": bpm + (rng(&mut state) % 20) as f64 - 10.0,
                "star_rating": base_stars + d as f64 * (0.4 + (rng(&mut state) % 100) as f64 / 100.0),
                "approach_rate": 4.0 + (rng(&mut state) % 60) as f64 / 10.0,
                "circle_size": 3.0 + (rng(&mut state) % 40) as f64 / 10.0,
                "overall_difficulty": 3.0 + (rng(&mut state) % 70) as f64 / 10.0,
                "drain_rate": 3.0 + (rng(&mut state) % 70) as f64 / 10.0,
                "last_played_ms": if rng(&mut state).is_multiple_of(5) { Some(1_700_000_000_000i64 + (rng(&mut state) % 200_000_000_000) as i64) } else { None },
                "preview_time_ms": 30_000,
            }));
        }
        ndiff += n_diffs;
        let mut set = serde_json::json!({
            "online_id": i as u64 + 1,
            "title": title,
            "artist": artist,
            "creator": creator,
            "tags": format!("{} {} tag{}", pick(&mut state, WORDS).to_lowercase(), pick(&mut state, WORDS).to_lowercase(), rng(&mut state) % 80),
            "source": "",
            "date_added_ms": 1_600_000_000_000i64 + (rng(&mut state) % 300_000_000_000) as i64,
            "files": {"audio.mp3": format!("{:064x}", rng(&mut state)), "bg.jpg": format!("{:064x}", rng(&mut state))},
            "difficulties": diffs,
        });
        if rng(&mut state).is_multiple_of(11) {
            set["title_unicode"] = serde_json::Value::String(pick(&mut state, UNICODE_TITLES).to_string());
            set["artist_unicode"] = serde_json::Value::String(pick(&mut state, UNICODE_ARTISTS).to_string());
        }
        sets.push(set);
        i += 1;
    }
    let collections: Vec<_> = coll_md5s
        .into_iter()
        .enumerate()
        .map(|(c, md5s)| serde_json::json!({"id": format!("coll-{c}"), "name": format!("Collection {c}"), "md5s": md5s}))
        .collect();
    let index = serde_json::json!({
        "schema": 1, "files_root": dir.join("files").to_str().unwrap(),
        "set_count": sets.len(), "difficulty_count": ndiff, "sets": sets, "collections": collections,
    });
    let p = dir.join("index.json");
    std::fs::write(&p, index.to_string()).unwrap();
    (p, sets.len(), ndiff)
}

fn stats(name: &str, mut ms: Vec<f64>) {
    ms.sort_by(f64::total_cmp);
    let n = ms.len();
    let median = ms[n / 2];
    let p99 = ms[(n * 99 / 100).min(n - 1)];
    let mean = ms.iter().sum::<f64>() / n as f64;
    println!("{name} n={n} mean={mean:.3}ms p50={median:.3}ms p99={p99:.3}ms max={:.3}ms", ms[n - 1]);
}

fn timed<F: FnMut()>(name: &str, reps: usize, mut f: F) {
    let mut ms = Vec::with_capacity(reps);
    for _ in 0..reps {
        let t0 = Instant::now();
        f();
        ms.push(t0.elapsed().as_secs_f64() * 1e3);
    }
    stats(name, ms);
}

fn rss_mb(label: &str) {
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &std::process::id().to_string()]).output();
    if let Ok(o) = out {
        let kb: f64 = String::from_utf8_lossy(&o.stdout).trim().parse().unwrap_or(0.0);
        println!("RSS {label} {:.1} MB", kb / 1024.0);
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let target: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(50_000);
    let reps: usize = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(20);
    let base = std::env::temp_dir().join(format!("biglib-bench-{}-{target}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).unwrap();
    let t0 = Instant::now();
    // BIGLIB_INDEX=<index.json>: skip generation (honest RSS for library+model without the generator's heap).
    let (index, nsets, ndiffs) = match std::env::var_os("BIGLIB_INDEX") {
        Some(p) => (std::path::PathBuf::from(p), 0, 0),
        None => gen_index(&base, target),
    };
    println!(
        "GEN target={target} sets={nsets} diffs={ndiffs} index_mb={:.1} gen={:.0}ms",
        std::fs::metadata(&index).unwrap().len() as f64 / 1e6,
        t0.elapsed().as_secs_f64() * 1e3
    );
    let songs = base.join("songs");
    let cache_dir = base.join("cache");

    let lib = {
        let t = Instant::now();
        let l = Library::open_with_cache(Some(&index), &songs, None).unwrap();
        println!("OPEN_NOCACHE {:.1}ms sets={} diffs={}", t.elapsed().as_secs_f64() * 1e3, l.sets().len(), l.sets().iter().map(|s| s.difficulties.len()).sum::<usize>());
        rss_mb("after open (no cache)");
        Arc::new(l)
    };
    {
        let t = Instant::now();
        let l = Library::open_with_cache(Some(&index), &songs, Some(&cache_dir)).unwrap();
        println!("OPEN_CACHE_MISS {:.1}ms (writes binary cache)", t.elapsed().as_secs_f64() * 1e3);
        drop(l);
    }
    {
        let t = Instant::now();
        let l = Library::open_with_cache(Some(&index), &songs, Some(&cache_dir)).unwrap();
        println!("OPEN_CACHE_HIT {:.1}ms sets={}", t.elapsed().as_secs_f64() * 1e3, l.sets().len());
    }
    // Library::search: first call builds haystacks.
    {
        let t = Instant::now();
        let hits = lib.search("camellia");
        println!("LIBSEARCH_FIRST camellia hits={} {:.1}ms (builds haystacks)", hits.len(), t.elapsed().as_secs_f64() * 1e3);
        timed("LIBSEARCH camellia", reps, || {
            std::hint::black_box(lib.search("camellia").len());
        });
        timed("LIBSEARCH the-common", reps, || {
            std::hint::black_box(lib.search("the").len());
        });
        timed("LIBSEARCH rare", reps, || {
            std::hint::black_box(lib.search("zxqvrare9").len());
        });
    }
    let t = Instant::now();
    let model = PreparedModel::new(&lib);
    println!("MODEL_PREPARED (build+warm 8 orders) {:.1}ms", t.elapsed().as_secs_f64() * 1e3);
    rss_mb("after model (+library search arena built above, still held)");

    let mut menu = Menu::new_prepared(Arc::clone(&lib), model);
    let mut scene = Scene::new();
    timed("MENU first build 1920x1080", 5, || {
        menu.build(&mut scene, 1920, 1080);
        // scene built; keep capacity with clear only
        scene.clear();
    });

    // Search-as-you-type: full query repeated, and progressive prefixes.
    for q in ["camellia", "the", "love", "zxqvrare9", "mapper42", "stars>5", "\"blue moon\"", "night insane", "ar>=9", "ar>=9 cs<=3.5", "\"insane\"!"] {
        timed(&format!("QUERY {q:?}"), reps, || {
            menu.set_query(q);
            std::hint::black_box(menu.result_counts());
        });
    }
    {
        let word = "camellia";
        let mut all = Vec::new();
        for len in 1..=word.len() {
            let pre = &word[..len];
            let mut ms = Vec::new();
            for _ in 0..5 {
                let t = Instant::now();
                menu.set_query(pre);
                ms.push(t.elapsed().as_secs_f64() * 1e3);
            }
            ms.sort_by(f64::total_cmp);
            println!("TYPING prefix {pre:?} median {:.3}ms counts {:?}", ms[2], menu.result_counts());
            all.extend(ms);
        }
        stats("TYPING camellia overall", all);
    }
    menu.set_query("");
    for mode in SortMode::ALL {
        let t = Instant::now();
        menu.set_sort(mode, false);
        println!("SORT {:?} {:.3}ms (one shot)", mode, t.elapsed().as_secs_f64() * 1e3);
    }
    menu.set_sort(SortMode::Title, false);
    for g in GroupMode::ALL {
        let t = Instant::now();
        menu.set_group(g);
        println!("GROUP {:?} {:.3}ms counts {:?} (one shot)", g, t.elapsed().as_secs_f64() * 1e3, menu.result_counts());
    }
    timed("GROUP Artist repeated", reps, || menu.set_group(GroupMode::Artist));
    timed("GROUP Collections repeated", reps, || menu.set_group(GroupMode::Collections));
    menu.set_group(GroupMode::None);
    menu.set_query("");

    timed("RANDOM F2", 50, || {
        menu.handle(Event::Key(Key::F(2)));
        std::hint::black_box(menu.selection());
    });

    // Scroll frames: wheel + update + build (the osu-menu frame path).
    timed("SCROLL frame (wheel+update+build)", 300, || {
        menu.handle(Event::Wheel(-1.0));
        menu.update(1.0 / 60.0);
        menu.build(&mut scene, 1920, 1080);
        // scene built; keep capacity with clear only
        scene.clear();
    });
    // Picking a map: selection change + detail load happens in update after DETAIL_DELAY; approximate with
    // select() on a known difficulty + one update.
    if let Some(first) = lib.sets().first() {
        let d0 = osu_library::DifficultyRef { set: osu_library::SetId(0), index: 0 };
        let _ = first;
        timed("SELECT set_selection+update", reps, || {
            menu.select(d0);
            menu.update(1.0 / 60.0);
            std::hint::black_box(menu.selection());
        });
    }
    if std::env::var_os("BIGLIB_KEEP").is_none() {
        let _ = std::fs::remove_dir_all(&base);
    } else {
        println!("KEPT {base:?}");
    }
}
