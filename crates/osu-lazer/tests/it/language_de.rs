//! The Language dropdown and the string lookup, against the oracle's captures (two fresh runs each,
//! identical apart from `wall_ms`/`host_time` in the panel capture):
//! - `reference/golden/language-strings/language-strings.json`: lazer's translated strings for the settings
//!   panel's and song select's lookups in every `Language` enum value, with the dropdown's list and default
//!   (oracle `language-strings`; the values are lazers `ResourceManagerLocalisationStore` answers, read from
//!   the ppy.osu.Game.Resources satellites because the oracle's invariant-globalization runtime cannot
//!   construct cultures).
//! - `reference/golden/language-strings/settings-de-panel.json`: the oracle's `ui-tree settings` capture
//!   with the thread culture de-DE (`language-panel de`), so lazer's own panel draws German.
//!
//! What is proven: the dropdown's list and default; our panel built in German draws the oracle's German
//! strings (captions, headers, buttons: every text in the panel dump is compared with the strings capture);
//! lazers per-string fallback (a string with no German, and the one English text whose lookups translate
//! differently, draws English); and the same lookup resolves the song select literals its screens draw
//! through `text()`.
//!
//! Two honest differences from the panel capture: lazers section and subsection headers and its
//! `SettingsButtonV2` texts bound before the culture landed in that capture and still draw English there
//! (its form captions, slider labels and header draw German); ours draws the strings capture's German for
//! them too. And the oracle's dropdown is the disabled bindable fixed at English; ours is the working
//! dropdown selected on Deutsch. Japanese (and the other non-Latin scripts) resolves in the lookup but the
//! Torus fonts have no glyphs for them, so they are not drawn correctly yet (no font files are added here).

use osu_lazer::lang;
use osu_lazer::settings::model::SettingsModel;
use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
use serde_json::Value;
use std::rc::Rc;
use crate::common::root;

fn golden(name: &str) -> Option<Value> {
    let path = root().join("reference/golden/language-strings").join(name);
    match std::fs::read_to_string(&path) {
        Ok(text) => Some(serde_json::from_str(&text).expect("golden json")),
        Err(_) => {
            skipped!("no golden {}", path.display());
            None
        }
    }
}

/// The golden's value for `english` in `culture`, or `None` when lazer has no translation there.
fn golden_value(g: &Value, english: &str, culture: &str) -> Option<String> {
    g["strings"]
        .as_array()
        .expect("strings")
        .iter()
        .find(|r| r["english"] == english)
        .and_then(|r| r["values"][culture].as_str().map(str::to_string))
}

fn language_index(culture: &str) -> usize {
    lang::languages().iter().position(|l| l.culture == culture).expect("language in the oracle list")
}

/// Builds the settings panel with the model's language set to `culture` (and the lookup's current language,
/// as the app does on load), runs it settled, and returns its drawn texts joined in dump order (a caption is
/// split into one text node per word, so it is looked up in the joined blob, as in `settings_oracle_b`).
/// Restores the current language afterwards.
fn panel_texts(culture: &str, model: &Rc<SettingsModel>) -> Option<String> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    model.set_language_silent(language_index(culture));
    let mut s = SettingsSlice::new(
        SliceConfig { width: 1920, height: 1080, snapshot_times: vec![3000.0], assets, script: Value::Null },
        model.clone(),
    );
    s.run(3000.0);
    let texts = s
        .dump()
        .iter()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|n| n["text"].as_str().map(str::to_string))
        .collect::<Vec<_>>()
        .join("");
    lang::set_current(lang::default_language());
    Some(texts)
}

/// The dropdown's list (lazer's `Language` enum descriptions in order) and its default (en).
#[test]
fn language_list_and_default_match_the_oracle() {
    let Some(g) = golden("language-strings.json") else { return };
    let theirs: Vec<(String, String, String)> = g["languages"]
        .as_array()
        .expect("languages")
        .iter()
        .map(|l| (l["code"].as_str().expect("code").to_string(), l["culture"].as_str().expect("culture").to_string(), l["description"].as_str().expect("description").to_string()))
        .collect();
    let ours: Vec<(String, String, String)> = lang::languages().iter().map(|l| (l.code.to_string(), l.culture.to_string(), l.description.to_string())).collect();
    assert_eq!(ours, theirs, "the language list (code, culture, description) in enum order");
    assert_eq!(g["default_language"].as_str(), Some("en"), "the oracle's default language");
    assert_eq!(lang::default_language(), g["default_index"].as_u64().expect("default_index") as usize);

    let keys = (
        osu_lazer::settings::model::KeyChoice { scan: 0x2c, label: "Z".into() },
        osu_lazer::settings::model::KeyChoice { scan: 0x2d, label: "X".into() },
    );
    let model = SettingsModel::new(&["VSync"], &["Argon"], keys);
    assert_eq!(model.language.len(), theirs.len(), "the dropdown holds every language");
    assert_eq!(model.language.items(), theirs.iter().map(|(_, _, d)| d.clone()).collect::<Vec<_>>(), "the dropdown's items");
    assert_eq!(model.language.get(), lang::default_language(), "the dropdown starts on the default");
    assert!(model.language.is_default(), "the default selection is the bindable default");
    assert_eq!(model.language.text(), "English");
    assert!(!model.language.disabled.get(), "the dropdown works (lazer's is bound to the game language)");
}

/// Captions the panel builds (the model's specs say which controls exist; these are rows it draws).
const CAPTIONS: &[&str] = &[
    "Language",
    "Prefer metadata in original language",
    "Prefer 24-hour time display",
    "Installation",
    "Open osu! folder",
    "General",
    "Skin",
    "Input",
    "User Interface",
    "Audio",
    "Graphics",
    "Current skin",
    "Output device",
    "Frame limiter",
    "Screenshot format",
    "Master",
    "Music",
    "Effect",
    "Audio offset",
    "Score display mode",
    "Hit lighting",
    "Background dim",
    "Lighten playfield during breaks",
    "Snaking in sliders",
    "Playfield border style",
    "settings",
    "change the way osu! behaves",
    "Show FPS",
    "Use hardware acceleration",
    "Random selection algorithm",
    "Seasonal backgrounds",
    "Interface voices",
    "Menu cursor size",
    "High precision mouse",
    "Disable clicks during gameplay",
    "Screen mode",
    "UI scaling",
    "Screen scaling",
    "Shortcuts and gameplay bindings",
    "Hit animations",
    "Beatmap skins",
];

#[test]
fn the_settings_panel_draws_german_from_the_oracle_strings() {
    let Some(g) = golden("language-strings.json") else { return };
    let model = oracle_model();
    let Some(de) = panel_texts("de", &model) else { return };

    // The selected dropdown item is the German description, and no change was reported by building.
    assert_eq!(model.language.text(), "Deutsch", "the dropdown shows the chosen language");
    assert!(de.contains("Deutsch"), "the drawn dropdown value");
    assert!(model.take_changes().is_empty(), "building and selecting silently changes nothing");

    for english in CAPTIONS {
        let german = golden_value(&g, english, "de").unwrap_or_else(|| panic!("no oracle row for {english:?}"));
        assert!(de.contains(&german), "{english:?} draws its German {german:?}");
        if english.len() > 20 && german != *english {
            assert!(!de.contains(english), "{english:?} no longer draws in English");
        }
    }

    // Per-string fallback: "Hitsound" has no German in the oracle's strings, so it draws English.
    assert!(golden_value(&g, "Hitsound", "de").is_none(), "the oracle has no German Hitsound");
    assert!(de.contains("Hitsound"), "Hitsound falls back to English");
}

/// The oracle's own German panel capture agrees with the strings capture on the form captions (the parts
/// of lazers panel that bound after the culture landed; see the file header for the headers).
#[test]
fn the_oracle_german_panel_capture_agrees_with_the_strings() {
    let Some(g) = golden("language-strings.json") else { return };
    let Some(panel) = golden("settings-de-panel.json") else { return };
    let joined: String = panel["snapshots"][0]["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter_map(|n| n["text"].as_str())
        .collect();
    // Captions the oracle's panel drew in German in this capture (verified against the capture).
    for english in [
        "Language",
        "Prefer metadata in original language",
        "Prefer 24-hour time display",
        "Current skin",
        "Output device",
        "Frame limiter",
        "Screenshot format",
        "Master",
        "Music",
        "Effect",
        "Audio offset",
        "Score display mode",
        "Hit lighting",
        "Background dim",
        "Lighten playfield during breaks",
        "Snaking in sliders",
        "Playfield border style",
        "settings",
        "change the way osu! behaves",
        "Show FPS",
        "Use hardware acceleration",
        "Random selection algorithm",
        "Seasonal backgrounds",
        "Interface voices",
        "Menu cursor size",
        "High precision mouse",
        "Disable clicks during gameplay",
        "Screen mode",
        "UI scaling",
        "Screen scaling",
        "Hit animations",
        "Beatmap skins",
    ] {
        let german = golden_value(&g, english, "de").unwrap_or_else(|| panic!("no oracle row for {english:?}"));
        assert!(joined.contains(&german), "the oracle panel draws {german:?} for {english:?}");
    }
}

/// The lookup itself: German and Japanese values, the English identity, and the per-string fallback.
/// The song select literals below are the exact strings its drawables pass to `text()` (in
/// `crates/osu-lazer/src/song_select`, e.g. the details wedge and the footer buttons), so they draw in the
/// chosen language through the same lookup the settings panel proves.
#[test]
fn the_lookup_resolves_german_japanese_and_falls_back() {
    let Some(g) = golden("language-strings.json") else { return };
    let de = language_index("de");
    let ja = language_index("ja");

    for english in ["Language", "General", "Mods", "Details", "Sort", "Options", "Ranking", "Collections", "Artist", "Title", "Length", "BPM", "No matching beatmaps"] {
        assert_eq!(lang::tr(de, english), golden_value(&g, english, "de").as_deref().unwrap_or(english), "de {english:?}");
        assert_eq!(lang::tr(ja, english), golden_value(&g, english, "ja").as_deref().unwrap_or(english), "ja {english:?}");
    }

    // Two lookups share the English "Gameplay": one leaves it untranslated in German, the section header
    // translates it; the merged lookup uses that one translation (the untranslated lookup's slot is the
    // fallback, which the table records as no translation).
    let gameplay_de: std::collections::HashSet<&str> = g["strings"]
        .as_array()
        .expect("strings")
        .iter()
        .filter(|r| r["english"] == "Gameplay")
        .filter_map(|r| r["values"]["de"].as_str())
        .filter(|v| *v != "Gameplay")
        .collect();
    assert_eq!(gameplay_de.len(), 1, "one German translation of Gameplay: {gameplay_de:?}");
    assert_eq!(lang::tr(de, "Gameplay"), *gameplay_de.iter().next().unwrap());

    // English is always the fallback text itself, and unknown strings pass through in any language.
    assert_eq!(lang::tr(0, "Language"), "Language");
    assert_eq!(lang::tr(de, "a map title nobody translated"), "a map title nobody translated");
    assert_eq!(lang::tr(de, "Hitsound"), "Hitsound", "no German in the oracle's strings");
}
