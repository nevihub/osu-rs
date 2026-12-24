//! The title wedge's marquees (`MarqueeContainer`) against lazer's own answer: `reference/golden/song-select-marquee/oracle.json`, made by
//! `ui-tree song-select --map reference/golden/song-select-marquee/long-title.osu --size 1920x1080 --times 0,800,1200,1600,2000,3000,5000,8000`
//! (two runs agree on every marquee box). The map is `reference/maps/linear.osu` with a title three times and an artist sixteen times as long, so
//! both overflow the wedge: the content waits one second, then scrolls at 50 px per second, and its copy follows 50 px behind.

use osu_lazer::song_select::data::{DifficultyInfo, OnlineStatus, SetInfo};
use osu_lazer::song_select::slice::{SliceConfig, SongSelectSlice};
use serde_json::Value;

use crate::common::root;

/// The left and right edges of every `MarqueeFlow` of a snapshot, in dump order (the title, then the artist).
fn flows(nodes: &Value) -> Vec<(f64, f64)> {
    nodes
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["type"] == "MarqueeFlow" && n["present"].as_bool() == Some(true))
        .map(|n| (n["quad"][0].as_f64().unwrap(), n["quad"][2].as_f64().unwrap()))
        .collect()
}

#[test]
fn long_titles_scroll_as_in_lazer() {
    let assets = root().join(".assets/lazer");
    let golden_path = root().join("reference/golden/song-select-marquee/oracle.json");
    if !assets.exists() || !golden_path.exists() {
        skipped!("no .assets/lazer or no marquee golden");
        return;
    }
    let golden: Value = serde_json::from_str(&std::fs::read_to_string(&golden_path).unwrap()).unwrap();
    let times: Vec<f64> = golden["snapshots"].as_array().unwrap().iter().map(|s| s["time"].as_f64().unwrap()).collect();

    let title = ["Dohna Dohna no Uta (Game Ver.)"; 3].join(" ");
    let artist = ["Tsukino"; 16].join(" / ");
    let mut set = SetInfo::new(1, &title, &artist, "Riana");
    set.status = OnlineStatus::None;
    set.difficulties = vec![DifficultyInfo { name: "GoldenMine's Hard".into(), star_rating: Some(3.4), circle_size: 4.0, approach_rate: 8.0, overall_difficulty: 5.0, drain_rate: 6.0, ..Default::default() }].into();
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: times.clone(), assets, sets: vec![set], select: Some((0, 0)), script: Value::Null };
    let mut slice = SongSelectSlice::new(cfg);
    slice.screen.set_global_beatmap(&mut slice.tree, Some((0, 0)));
    slice.run(times.iter().cloned().fold(0.0, f64::max));
    let ours = slice.document("song-select-marquee");

    let mut checked = 0;
    for (g, o) in golden["snapshots"].as_array().unwrap().iter().zip(ours["snapshots"].as_array().unwrap()) {
        let t = g["time"].as_f64().unwrap();
        if t < 800.0 {
            continue;
        }
        let (want, got) = (flows(&g["nodes"]), flows(&o["nodes"]));
        assert_eq!(want.len(), 2, "t={t}: the oracle has the title and artist marquees");
        assert_eq!(got.len(), want.len(), "t={t}: marquees {got:?} vs {want:?}");
        for (w, x) in want.iter().zip(&got) {
            assert!((w.0 - x.0).abs() <= 0.5 && (w.1 - x.1).abs() <= 0.5, "t={t}: marquee flow {x:?} vs {w:?}");
        }
        checked += 1;
    }
    assert!(checked >= 6, "snapshots checked: {checked}");
}
