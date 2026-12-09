//! Skin sound lookup against the oracle's `sound-skin` target (`tools/lazer-oracle/SoundSkinTarget.cs`):
//! lazer's own `SkinManager.GetSample` chain (`AllSources`: the selected skin, the classic skin behind a
//! folder skin, the Triangles skin last) asked for a fixed list of hit samples and plain samples.
//! Goldens `reference/golden/sound-skin/{user,argon,argon-pro,triangles,classic}.json` (two fresh oracle
//! runs each, identical apart from `wall_ms`/`host_time`; capture: `crates/osu-app/check/capture_sound_skin.sh`).
//!
//! Ours: hit and plain samples go through `SkinLayers` (`sounds/plan.rs`, the plan's lookup), the two
//! fountain samples through `FountainAudio::candidates` (the order `load_with` tries). The user skin is
//! rebuilt here in a temp folder with the file list of `crates/osu-app/check/make_sound_test_skin.py`
//! (never a real skin's files); the classic fall-back is lazer's classic skin folder as the app loads it.
//! A `Skin` cannot be shared between the layers and the fountain candidates, so the same folder is
//! opened twice (the file list is the same).
//!
//! Compared per query: which layer answers (`current` = the selected skin (a folder skin, the classic
//! skin, or the built-in skin's resources), `fallback` = the classic skin behind a folder skin,
//! `triangles` = lazer's Triangles resources) and the lookup name that matched (`Sample.Name` on the
//! oracle side; for resources, the spelling found in the flat resource file name). Not compared: which
//! extension a store prefers when a skin has several (`wav`/`mp3`/`ogg`): the oracle's sample carries
//! only the lookup name. Silent files are not in the test skin (the hand-written tables in
//! `skin_sounds.rs` cover the silent outcome).

use osu_app::fountain_audio::FountainAudio;
use osu_app::sounds::plan::{Builtin, Layer, Layers, Resources, SkinLayers};
use osu_app::sounds::Outcome;
use osu_core::{Bank, HitSample, SampleClass, SampleName};
use osu_skin::{Skin, SkinOptions};
use serde_json::Value;
use std::path::Path;

use crate::common::{read_json, root};

const FILES: [&str; 8] = [
    "normal-hitnormal.wav",
    "hitnormal.wav",
    "soft-hitwhistle.wav",
    "soft-hitwhistle2.wav",
    "normal-hitclap.mp3",
    "Gameplay/normal-hitfinish.wav",
    "combobreak.wav",
    "fountain-shoot.wav",
];
const SKIN_INI: &str = "[General]\nName: osu-rs sound lookup test\nVersion: 2.7\nLayeredHitSounds: 1\n";

/// A wav with a few samples (the bytes `check/make_sound_test_skin.py` writes).
fn wav(byte: u8) -> Vec<u8> {
    let data = [byte, 0, byte, 0];
    let mut v = Vec::with_capacity(48);
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&((36 + data.len()) as u32).to_le_bytes());
    v.extend_from_slice(b"WAVEfmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&[1, 0, 1, 0]);
    v.extend_from_slice(&44100u32.to_le_bytes());
    v.extend_from_slice(&88200u32.to_le_bytes());
    v.extend_from_slice(&[2, 0, 16, 0]);
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data.len() as u32).to_le_bytes());
    v.extend_from_slice(&data);
    v
}

/// The test skin folder in a temp folder, as the oracle's `--skin-folder` imported it.
fn user_skin_dir() -> tempfile::TempDir {
    let dir = tempfile::Builder::new().prefix("sound-oracle-skin-").tempdir().expect("temp folder");
    std::fs::create_dir(dir.path().join("Gameplay")).expect("Gameplay folder");
    for (i, name) in FILES.iter().enumerate() {
        let byte = 40u8.wrapping_add((i as u8).wrapping_mul(17));
        std::fs::write(dir.path().join(name), wav(byte)).unwrap_or_else(|e| panic!("{name}: {e}"));
    }
    std::fs::write(dir.path().join("skin.ini"), SKIN_INI).expect("skin.ini");
    dir
}

fn open(dir: &Path) -> Skin {
    Skin::from_folder(dir, SkinOptions::default()).expect("the test skin opens")
}

fn golden(name: &str) -> Option<Value> {
    let path = root().join("reference/golden/sound-skin").join(name);
    path.exists().then(|| read_json(&path))
}

fn sample_name(s: &str) -> SampleName {
    match s {
        "hitnormal" => SampleName::HitNormal,
        "hitwhistle" => SampleName::HitWhistle,
        "hitfinish" => SampleName::HitFinish,
        "hitclap" => SampleName::HitClap,
        "slidertick" => SampleName::SliderTick,
        "sliderslide" => SampleName::SliderSlide,
        "sliderwhistle" => SampleName::SliderWhistle,
        "spinnerspin" => SampleName::SpinnerSpin,
        "spinnerbonus" => SampleName::SpinnerBonus,
        other => panic!("unknown sample name {other}"),
    }
}

fn bank(s: &str) -> Bank {
    match s {
        "normal" => Bank::Normal,
        "soft" => Bank::Soft,
        "drum" => Bank::Drum,
        other => panic!("unknown bank {other}"),
    }
}

/// `Samples.Gameplay.Argon.normal-hitnormal.wav` -> `Gameplay/Argon/normal-hitnormal`.
fn lookup_from_flat(file: &str) -> String {
    let flat = file.strip_prefix("Samples.").unwrap_or(file);
    let flat = flat.rsplit_once('.').map_or(flat, |(stem, _)| stem);
    flat.replace('.', "/")
}

fn oracle_label(source: i64, source_type: &str) -> String {
    if source < 0 {
        return "none".to_string();
    }
    if source == 0 {
        return "current".to_string();
    }
    match source_type {
        "TrianglesSkin" => "triangles".to_string(),
        "DefaultLegacySkin" => "fallback".to_string(),
        other => panic!("unexpected oracle source type {other} at {source}"),
    }
}

/// The layer label and matched lookup of one of our resolutions, in the oracle's words. `hit_lookups`
/// are the names a lookup started from, for telling the built-in skin's own resources (`current`) from
/// the Triangles skin's (`triangles`): for each of them the built-in spellings are tried inside the
/// built-in skin, the bare spelling again in the Triangles skin.
fn ours_label(layer: Layer, lookup: &str, file: &str, builtin: Option<Builtin>, hit_lookups: &[String], resources: Option<&Resources>) -> (String, String) {
    match layer {
        Layer::Skin | Layer::Beatmap => ("current".to_string(), lookup.to_string()),
        Layer::Fallback => ("fallback".to_string(), lookup.to_string()),
        Layer::Resources => {
            if !file.is_empty() {
                let found = lookup_from_flat(file);
                let from_builtin = builtin.is_some_and(|b| hit_lookups.iter().any(|n| b.resource_names(n).iter().any(|s| s == &found)));
                return ((if from_builtin { "current" } else { "triangles" }).to_string(), found);
            }
            // Silent resource (an empty wav in lazer's resources, e.g. ArgonPro's soft sliderslide):
            // the plan reports the layer without the file, so re-walk the spellings to the silent one.
            if let Some(res) = resources {
                let mut spellings: Vec<(bool, String)> = Vec::new();
                if let Some(b) = builtin {
                    for n in hit_lookups {
                        spellings.extend(b.resource_names(n).into_iter().map(|s| (true, s)));
                    }
                }
                for n in hit_lookups {
                    spellings.push((false, n.clone()));
                }
                for (from_builtin, spelling) in &spellings {
                    if let Some((_, bytes)) = res.get(spelling)
                        && osu_skin::is_silent(&bytes)
                    {
                        return ((if *from_builtin { "current" } else { "triangles" }).to_string(), spelling.clone());
                    }
                }
            }
            ("triangles".to_string(), lookup.to_string())
        }
    }
}

fn check(name: &str, layers: &SkinLayers, fountain_user: Option<&Skin>, fountain_fallback: Option<&Skin>, builtin: Option<Builtin>, asset_dir: &Path) {
    let Some(gold) = golden(name) else {
        skipped!("no golden reference/golden/sound-skin/{name}.json");
        return;
    };
    let snap = &gold["snapshots"][0];
    let sources: Vec<&str> = snap["sound_sources"].as_array().expect("sources").iter().map(|s| s["type"].as_str().expect("type")).collect();
    let queries = snap["sound_lookup"].as_array().expect("queries");
    assert!(!queries.is_empty(), "{name}: no queries in the golden");

    let mut checked = 0;
    for q in queries {
        let source = q["source"].as_i64().expect("source");
        let want_label = oracle_label(source, if source < 0 { "" } else { sources[source as usize] });
        let want_lookup = q["lookup"].as_str().unwrap_or_default().to_string();
        let (have_label, have_lookup) = if q["kind"] == "hit" {
            let custom = q["custom_bank"].as_i64().expect("custom_bank") as i32;
            let sample = HitSample {
                name: sample_name(q["name"].as_str().expect("name")),
                bank: bank(q["bank"].as_str().expect("bank")),
                suffix: (custom >= 2).then_some(custom),
                volume: 100,
                use_beatmap_samples: custom >= 1,
                editor_auto_bank: true,
                class: SampleClass::Legacy,
                layered: false,
                bank_specified: true,
                filename: None,
            };
            let lookups: Vec<String> = sample.lookup_names().map(|n| n.to_string()).collect();
            let r = layers.hit(&sample).unwrap_or_else(|e| panic!("{name} {:?}: {e}", sample.name));
            match r.outcome {
                Outcome::Found(layer) | Outcome::Silent(layer) => ours_label(layer, &r.lookup, r.file.as_ref().map_or("", |(file, _)| file.as_str()), builtin, &lookups, layers.resources.as_ref()),
                Outcome::NotFound => ("none".to_string(), String::new()),
            }
        } else if q["name"].as_str().is_some_and(|n| n.contains("fountain")) {
            let plain = q["name"].as_str().expect("name");
            match FountainAudio::candidates(fountain_user, fountain_fallback, builtin, Some(asset_dir), plain).into_iter().next() {
                Some(c) => ours_label(c.layer, &c.lookup, &c.file, builtin, &[plain.to_string()], layers.resources.as_ref()),
                None => ("none".to_string(), String::new()),
            }
        } else {
            let plain = q["name"].as_str().expect("name");
            let r = layers.plain(plain).unwrap_or_else(|e| panic!("{name} {plain}: {e}"));
            match r.outcome {
                Outcome::Found(layer) | Outcome::Silent(layer) => ours_label(layer, &r.lookup, r.file.as_ref().map_or("", |(file, _)| file.as_str()), builtin, &[plain.to_string()], layers.resources.as_ref()),
                Outcome::NotFound => ("none".to_string(), String::new()),
            }
        };
        assert_eq!(
            (have_label.as_str(), have_lookup.as_str()),
            (want_label.as_str(), want_lookup.as_str()),
            "{name} {} {} {}: ours ({have_label}, {have_lookup}), lazer ({want_label}, {want_lookup})",
            q["kind"].as_str().unwrap_or(""),
            q["name"].as_str().unwrap_or(""),
            q["bank"].as_str().unwrap_or("")
        );
        checked += 1;
    }
    eprintln!("sound-skin {name}: {checked} queries match (sources: {})", sources.join(", "));
}

fn resources(asset_dir: &Path) -> Option<Resources> {
    Some(Resources::Dir(asset_dir.to_path_buf()))
}

#[test]
fn user_skin_lookup_matches_the_oracle() {
    let Some(asset_dir) = osu_app::skin::asset_dir() else {
        skipped!("lazer's resources are not extracted");
        return;
    };
    let Some(classic) = osu_app::legacy::classic_skin() else {
        skipped!("lazer's classic skin is not extracted");
        return;
    };
    let dir = user_skin_dir();
    let layers = SkinLayers {
        user: Some(open(dir.path())),
        fallback: Some(classic),
        builtin: None,
        resources: resources(&asset_dir),
        ..Default::default()
    };
    let fountain_fallback = osu_app::legacy::classic_skin();
    let fountain_user = open(dir.path());
    check("user.json", &layers, Some(&fountain_user), fountain_fallback.as_ref(), None, &asset_dir);
}

#[test]
fn builtin_skins_lookup_match_the_oracle() {
    let Some(asset_dir) = osu_app::skin::asset_dir() else {
        skipped!("lazer's resources are not extracted");
        return;
    };
    for (golden_name, builtin) in [("argon.json", Builtin::Argon), ("argon-pro.json", Builtin::ArgonPro), ("triangles.json", Builtin::Triangles)] {
        let layers = SkinLayers { builtin: Some(builtin), resources: resources(&asset_dir), ..Default::default() };
        check(golden_name, &layers, None, None, Some(builtin), &asset_dir);
    }
}

#[test]
fn classic_skin_lookup_matches_the_oracle() {
    let Some(asset_dir) = osu_app::skin::asset_dir() else {
        skipped!("lazer's resources are not extracted");
        return;
    };
    let Some(classic) = osu_app::legacy::classic_skin() else {
        skipped!("lazer's classic skin is not extracted");
        return;
    };
    let layers = SkinLayers { user: Some(classic), builtin: None, resources: resources(&asset_dir), ..Default::default() };
    let fountain_user = osu_app::legacy::classic_skin();
    check("classic.json", &layers, fountain_user.as_ref(), None, None, &asset_dir);
}

#[test]
fn the_golden_sources_are_the_expected_chains() {
    // Guard against capturing the wrong chain: the first source's type names the selected skin.
    for (name, first) in [("user.json", "LegacySkin"), ("argon.json", "ArgonSkin"), ("argon-pro.json", "ArgonProSkin"), ("triangles.json", "TrianglesSkin"), ("classic.json", "DefaultLegacySkin")] {
        let Some(gold) = golden(name) else {
            skipped!("no golden reference/golden/sound-skin/{name}");
            return;
        };
        let sources = &gold["snapshots"][0]["sound_sources"];
        assert_eq!(sources[0]["type"].as_str(), Some(first), "{name}");
        assert_eq!(sources[sources.as_array().expect("sources").len() - 1]["type"].as_str(), Some("TrianglesSkin"), "{name}");
    }
}
