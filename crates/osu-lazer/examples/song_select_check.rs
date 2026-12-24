//! Runs the song select carousel (`osu_lazer::song_select`) headless on the maps the oracle's `song-select` target imports and writes a tree
//! dump of the `BeatmapCarousel` subtree in the oracle's JSON shape.
//!
//! ```text
//! cargo run --release -p osu-lazer --example song_select_check -- <out.json> <width> <height> [--times 0,1000,2000]
//! python -I crates/osu-lazer/check/ss_subset.py <oracle dump.json> <out golden subset.json>
//! python -I tools/ui-compare/ui_compare.py tree <golden subset.json> <out.json>
//! ```
//!
//! The oracle (`tools/lazer-oracle/scripts`, `ui-tree song-select --map linear.osu --import-maps "catmull+multi_bpm+stacks,perfect_curve,
//! repeat_sliders+long_hard,snd_vol"`) lists one set per import group; the metadata is read from the maps in `reference/maps`. The star
//! ratings are the oracle's own (`StarRatingDisplay` of the selected difficulty and the colours of the spread circles; lazer computes them
//! from the difficulty calculator, which this crate does not have).

use osu_lazer::song_select::data::{DifficultyInfo, OnlineStatus, SetInfo};
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use std::path::PathBuf;

fn diff(name: &str, stars: f64, cs: f32, ar: f32, od: f32, hp: f32) -> DifficultyInfo {
    DifficultyInfo { name: name.into(), rare: Some(Box::new(osu_core::Rare { author: author_of_map(name).to_string(), ..Default::default() })), star_rating: Some(stars), circle_size: cs, approach_rate: ar, overall_difficulty: od, drain_rate: hp, ..Default::default() }
}

/// `BeatmapMetadata.Author` of the oracle's maps (the `Creator:` line of each `reference/maps` file): a difficulty's own mapper, which
/// differs from the set's in the oracle's sets.
fn author_of_map(difficulty: &str) -> &'static str {
    match difficulty {
        "GoldenMine's Hard" => "Riana",
        "Normal" => "DJPop",
        "kiai only" => "Yumerios",
        "Yudragen's Extreme" => "ponbot",
        "Expert" => "Elcheer",
        "Keitaro & Yusomi's Hard" => "Yusomi",
        "Snowy Delight" => "Kuse",
        "pewdekz' EARPHONE WARNING (IM NOT JOKING)" => "mrekk",
        _ => "",
    }
}

fn set(id: u64, title: &str, artist: &str, creator: &str, diffs: Vec<DifficultyInfo>) -> SetInfo {
    let mut s = SetInfo::new(id, title, artist, creator);
    s.status = OnlineStatus::None;
    s.difficulties = diffs.into();
    s
}

/// The star rating whose spectrum colour is `rgb` (the spread circles of the oracle's dump carry it) among those that floor to the oracle's star
/// text `text` (`FormatStarRating` floors to 2 places): the colour alone is not exact enough to tell 0.80 from 0.81.
fn star_of(rgb: [f32; 3], text: f64) -> f64 {
    let mut best = (f64::MAX, text);
    let mut s = text;
    while s < text + 0.0099 {
        let c = osu_lazer::song_select::theme::for_star_difficulty(s);
        let d = ((c.r - rgb[0]) as f64).powi(2) + ((c.g - rgb[1]) as f64).powi(2) + ((c.b - rgb[2]) as f64).powi(2);
        if d < best.0 {
            best = (d, s);
        }
        s += 0.0005;
    }
    best.1
}

/// The oracle's library: the sets of its import list, with the stars read back from its dump.
pub fn oracle_sets() -> Vec<SetInfo> {
    let sd = star_of([0.291534, 0.688757, 0.994037], 0.80);
    let car = [star_of([0.976263, 0.832367, 0.376736], 3.59), star_of([0.620167, 0.336917, 0.802269], 6.26)];
    let che = [star_of([0.67157, 0.983564, 0.325448], 2.73), star_of([0.981386, 0.776932, 0.383626], 3.71), star_of([0.402978, 0.38716, 0.869113], 6.69)];
    let dohna = 3.40;
    // the colour alone reads back 5.44; the oracle's star text of this difficulty is "5.43" (`StarRatingDisplay`, a PanelBeatmap shows it when selected)
    let soaker = 5.43;
    vec![
        {
            let mut s = set(1, "Dohna Dohna no Uta (Game Ver.)", "Tsukino", "Riana", vec![diff("GoldenMine's Hard", dohna, 4.0, 8.0, 5.0, 6.0)]);
            // the metadata of reference/maps/linear.osu (the details area's Details tab shows them)
            s.song_source = "ドーナドーナ いっしょにわるいことをしよう".into();
            s.tags = "dona Issho ni Warui Koto o Shiyou アリスソフト alicesoft vn visual novel eroge japanese video game size pop jpop j-pop アリスサウンドアルバム Vol.33 alice sound album chocomochi goldenmine KuBsNia_ZhoYL_ kuse interlude- lude hoto cocoa heilia buckfro i_love_jrszz i love jrszz 水夏える minatsu eru muse dash".into();
            s
        },
        set(
            2,
            "Cheer! ~Makkana Kimochi~",
            "Sakai Kanako",
            "DJPop",
            vec![diff("Normal", che[0], 5.0, 5.0, 4.0, 4.0), diff("kiai only", che[1], 3.8, 8.0, 6.5, 5.5), diff("Yudragen's Extreme", che[2], 4.0, 9.4, 8.2, 5.8)],
        ),
        set(3, "Super Soaker", "Wavves", "Elcheer", vec![diff("Expert", soaker, 3.8, 9.2, 8.0, 5.0)]),
        set(4, "Cardinal Rave", "TAROLIN feat. Katakiri Rekka", "Yusomi", vec![diff("Keitaro & Yusomi's Hard", car[0], 4.0, 8.0, 6.0, 5.0), diff("Snowy Delight", car[1], 4.2, 9.3, 8.5, 4.0)]),
        set(5, "bruh bruh bruh", "bruh", "mrekk", vec![diff("pewdekz' EARPHONE WARNING (IM NOT JOKING)", sd, 0.2, 0.0, 10.0, 10.0)]),
    ]
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: song_select_check <out.json> <width> <height> [--times 0,1000,2000]");
        std::process::exit(2);
    }
    let out = PathBuf::from(&args[1]);
    let width: u32 = args[2].parse().expect("width");
    let height: u32 = args[3].parse().expect("height");
    let times: Vec<f64> = match args.iter().position(|a| a == "--times") {
        Some(i) => args[i + 1].split(',').map(|t| t.parse().expect("time")).collect(),
        None => vec![0.0, 1000.0, 2000.0],
    };
    let end = times.iter().cloned().fold(0.0, f64::max);
    // --script <file>: the oracle's input script (tools/lazer-oracle/scripts/song-select-events.json)
    let script: serde_json::Value = match args.iter().position(|a| a == "--script") {
        Some(i) => serde_json::from_str(&std::fs::read_to_string(&args[i + 1]).expect("script file")).expect("script json"),
        None => serde_json::Value::Null,
    };
    let mut sets = oracle_sets();
    // the oracle's selected map (linear.osu): 1:33 long at 152 BPM
    let row = &mut std::sync::Arc::make_mut(&mut sets[0].difficulties)[0];
    (row.length_ms, row.bpm) = (93_000.0, 152.0);
    let cfg = SliceConfig { width, height, snapshot_times: times, assets: PathBuf::from(".assets/lazer"), sets, select: Some((0, 0)), script };
    let mut slice = SongSelectSlice::new(cfg);
    // the oracle's selected map (linear.osu): its object counts (the library does not carry them)
    slice.screen.object_counts = Box::new(|_, _| (111, 133, 1));
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.run(end);
    slice.write_document(&out).expect("write the dump");
    println!("{}: {} snapshots", out.display(), slice.snapshots.len());
}
