//! `System.Random(seed)` of .NET, compared with the numbers lazer's runtime printed (`reference/golden/mod-probe.json`): Random,
//! Target Practice and the seeds of both depend on it being exact.

use std::path::Path;

use osu_core::{load_playable, nightcore_events, BeatSample, DotNetRandom, Mods};

/// Nightcore's drum beats against lazer's own `NightcoreBeatContainer` (oracle `ui-tree player --mods NC --trace`, goldens
/// `reference/golden/mods-proof/ui-nc/<map>.json`, two runs identical but for `wall_ms`): the trace lists every `Gameplay/nightcore-*`
/// sample lazer played with its host time. The host time becomes map time by the line through the two snapshots (host time against
/// `gameplay_time`); a beat is heard in the first 4 ms host frame after it (6 map ms at rate 1.5), so ours must match in order, name and
/// time within 10 ms. The reference maps have tick rate 1 or 0.5, so the hat (tick rates that are multiples of 2) is not exercised.
#[test]
fn nightcore_beats_match_lazer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut checked = 0;
    for map in ["linear", "multi_bpm", "long_hard"] {
        let dump = root.join(format!("reference/golden/mods-proof/ui-nc/{map}.json"));
        let Ok(text) = std::fs::read_to_string(&dump) else {
            assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some_and(|v| v == "1"), "{} is missing", dump.display());
            continue;
        };
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        let snaps = v["snapshots"].as_array().unwrap();
        let (t1, g1) = (snaps[0]["time"].as_f64().unwrap(), snaps[0]["gameplay_time"].as_f64().unwrap());
        let (t2, g2) = (snaps[1]["time"].as_f64().unwrap(), snaps[1]["gameplay_time"].as_f64().unwrap());
        let rate = (g2 - g1) / (t2 - t1);
        assert!((rate - 1.5).abs() < 0.01, "{map}: clock rate {rate}");
        let to_map = |t: f64| g1 + (t - t1) * rate;
        let theirs: Vec<(String, f64)> = v["trace"].as_array().unwrap().iter().filter(|e| e["kind"] == "sample" && e["name"].as_str().unwrap().starts_with("Gameplay/nightcore")).map(|e| (e["name"].as_str().unwrap().to_string(), to_map(e["t"].as_f64().unwrap()))).collect();
        assert!(theirs.len() > 10, "{map}: only {} nightcore samples in the trace", theirs.len());
        let bytes = std::fs::read(root.join(format!("reference/maps/{map}.osu"))).unwrap();
        let beatmap = load_playable(&bytes, &Mods::from_codes("DT").unwrap()).unwrap();
        let (lo, hi) = (theirs[0].1 - 10.0, theirs.last().unwrap().1 + 10.0);
        let ours: Vec<(String, f64)> = nightcore_events(&beatmap.control_points, beatmap.difficulty.slider_tick_rate, 0.0, hi + 1.0)
            .into_iter()
            .filter(|e| e.time >= lo)
            .map(|e| {
                let name = match e.sample {
                    BeatSample::NightcoreHat => "Gameplay/nightcore-hat",
                    BeatSample::NightcoreClap => "Gameplay/nightcore-clap",
                    BeatSample::NightcoreKick => "Gameplay/nightcore-kick",
                    BeatSample::NightcoreFinish => "Gameplay/nightcore-finish",
                    other => panic!("{other:?}"),
                };
                (name.to_string(), e.time)
            })
            .collect();
        assert_eq!(ours.len(), theirs.len(), "{map}: beat count; ours {ours:?} lazer {theirs:?}");
        let mut worst: f64 = 0.0;
        for (o, t) in ours.iter().zip(&theirs) {
            assert_eq!(o.0, t.0, "{map}: sample at {} / {}", o.1, t.1);
            let d = t.1 - o.1;
            worst = worst.max(d.abs());
            assert!(d.abs() <= 10.0, "{map}: {} ours {} lazer {}", o.0, o.1, t.1);
        }
        eprintln!("{map}: {} nightcore beats equal, worst time difference {worst:.1} ms", ours.len());
        checked += 1;
    }
    assert!(checked > 0 || std::env::var_os("OSU_RS_ALLOW_SKIP").is_some_and(|v| v == "1"));
}

#[test]
fn dotnet_random_matches_the_oracle_streams() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/golden/mod-probe.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some_and(|v| v == "1"), "{} is missing; run make-golden.ps1 -Stage mods", path.display());
        return;
    };
    // one stream per line: {"seed":0,"doubles":[...]}. The numbers are read with `str::parse` (serde_json's default float reader can
    // be one unit in the last place off, and this test is about the last place).
    let mut streams = 0;
    for line in text.lines().filter(|l| l.contains("\"doubles\"")) {
        let seed: i32 = line.split("\"seed\":").nth(1).unwrap().split(',').next().unwrap().trim().parse().unwrap();
        let list = line.split("\"doubles\":[").nth(1).unwrap().split(']').next().unwrap();
        let mut rng = DotNetRandom::new(seed);
        let mut n = 0;
        for (i, want) in list.split(',').enumerate() {
            let want: f64 = want.trim().parse().unwrap();
            assert_eq!(rng.next_double(), want, "seed {seed}, value {i}");
            n += 1;
        }
        assert_eq!(n, 24);
        streams += 1;
    }
    assert!(streams >= 6, "only {streams} streams in {}", path.display());
}
