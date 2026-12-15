//! The second half of the settings overlay (Screenshot format to Keyboard bindings in `docs/PORT-CHECKLIST.md`) against the oracle's
//! `settings-b` dump (`reference/golden/settings-b/settings-b.json`, two byte-identical runs, `tools/lazer-oracle/SettingsBCommand.cs`):
//! for each row the panel caption (checked in the built panel's texts), the control kind, and lazer's default with its range or options
//! (checked in the model's spec tables and fields). Rows osu-rs builds no control for (no feature behind them: `available: false` in the
//! model) are checked the other way: their caption is not in the panel, and their spec still carries lazer's default.
//! Output device lists the host's real devices, so only its shape is compared: the empty first item shown as "Default" and index 0.
//! The volumes precision is compared: lazer's panel sliders are the framework config bindables bound into the audio manager
//! (range 0..1, precision 0.01, defaults overridden by the game to 0.6).

use osu_lazer::settings::keys::{read_only_rows, readable_key};
use osu_lazer::settings::model::{CHOICES, FLAGS, NUMS, SettingsModel};
use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
use std::rc::Rc;
use crate::common::{golden_json, root};

/// All texts of the built panel (the oracle's own model values) joined in dump order, for the caption checks: a caption is split
/// into one text node per word, so it is looked up in the joined blob, not in a set of whole texts.
fn panel_texts() -> Option<String> {
    panel_texts_with(false)
}

fn panel_texts_with(app_extras: bool) -> Option<String> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut s = SettingsSlice::with_app_extras(
        SliceConfig { width: 1920, height: 1080, snapshot_times: vec![3000.0], assets, script: serde_json::Value::Null },
        oracle_model(),
        app_extras,
    );
    s.run(3000.0);
    Some(
        s.dump()
            .iter()
            .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
            .filter_map(|n| n["text"].as_str().map(str::to_string))
            .collect::<Vec<_>>()
            .join(""),
    )
}

fn has(texts: &str, caption: &str) -> bool {
    texts.contains(caption)
}

/// A float bindable's value as lazer writes it (the f32 widened to double).
fn f32w(v: f64) -> f64 {
    v as f32 as f64
}

#[test]
fn settings_b_rows_match_the_oracle() {
    let Some(g) = golden_json(&root().join("reference/golden/settings-b/settings-b.json")) else { return };
    let Some(texts) = panel_texts() else { return };
    // A fresh model (not the oracle-host one, whose volume defaults mirror the headless host's 1.0): the spec defaults are the model's own.
    let keys = (
        osu_lazer::settings::model::KeyChoice { scan: 0x2c, label: "Z".into() },
        osu_lazer::settings::model::KeyChoice { scan: 0x2d, label: "X".into() },
    );
    let model: Rc<SettingsModel> = Rc::new(SettingsModel::new(
        &["VSync", "2x refresh rate", "4x refresh rate", "8x refresh rate", "Basically unlimited"],
        &["Argon", "Argon Pro", "Triangles", "Classic", "Retro"],
        keys,
    ));
    let rows = g["settings"].as_array().expect("settings");
    assert_eq!(rows.len(), 21, "the golden holds every row of the second half");

    // The rows the panel builds (their caption is a text of the panel), and the rows it leaves out.
    const BUILT: &[&str] = &[
        "screenshot_format", "screenshot_cursor", "output_device", "positional", "master_volume", "inactive_volume", "music_volume", "effect_volume",
        "hitsound_volume", "audio_offset", "auto_offset", "menu_tips", "menu_voice", "seasonal", "random_algorithm", "show_unicode",
    ];
    const OMITTED: &[&str] = &["legacy_audio", "show_converted"];

    for row in rows {
        let id = row["id"].as_str().expect("id");
        let caption = row["caption"].as_str().expect("caption");
        match row["control"].as_str().expect("control") {
            "checkbox" => {
                let spec = FLAGS.iter().find(|f| f.key == id).unwrap_or_else(|| panic!("no flag spec {id}"));
                assert_eq!(spec.default, row["default"].as_bool().expect("bool default"), "{id} default");
                assert_eq!(model.flag(id).default_value(), spec.default, "{id} model default");
                assert_eq!(spec.available, BUILT.contains(&id), "{id}: built in the panel exactly when available");
            }
            "slider" => {
                // (default, min, max, precision, is_f32) of ours, from the spec table or the model field.
                let ours: (f64, f64, f64, f64, bool) = match id {
                    "positional" => {
                        let spec = NUMS.iter().find(|n| n.key == id).expect("positional spec");
                        (spec.default, spec.min, spec.max, spec.precision, spec.single)
                    }
                    "master_volume" => {
                        let m = &model.master;
                        (m.default_value(), m.min(), m.max(), m.precision(), m.is_f32())
                    }
                    "inactive_volume" => {
                        let m = &model.inactive_volume;
                        (m.default_value(), m.min(), m.max(), m.precision(), m.is_f32())
                    }
                    "music_volume" => {
                        let m = &model.music;
                        (m.default_value(), m.min(), m.max(), m.precision(), m.is_f32())
                    }
                    "effect_volume" => {
                        let m = &model.effects;
                        (m.default_value(), m.min(), m.max(), m.precision(), m.is_f32())
                    }
                    "hitsound_volume" => {
                        let m = &model.hitsound;
                        (m.default_value(), m.min(), m.max(), m.precision(), m.is_f32())
                    }
                    "audio_offset" => {
                        let m = &model.offset;
                        (m.default_value(), m.min(), m.max(), m.precision(), m.is_f32())
                    }
                    other => panic!("unexpected slider {other}"),
                };
                assert_eq!(row["number_type"].as_str().expect("number_type"), if ours.4 { "float" } else { "double" }, "{id} number type");
                let (def, min, max, prec) = (row["default"].as_f64().expect("default"), row["min"].as_f64().expect("min"), row["max"].as_f64().expect("max"), row["precision"].as_f64().expect("precision"));
                if ours.4 {
                    // a float bindable: lazer writes the widened f32, ours holds the f64 literal
                    assert_eq!(f32w(ours.0), def, "{id} default");
                    assert_eq!(f32w(ours.3), prec, "{id} precision");
                } else {
                    assert_eq!(ours.0, def, "{id} default");
                    assert_eq!(ours.3, prec, "{id} precision");
                }
                assert_eq!((ours.1, ours.2), (min, max), "{id} range");
            }
            "dropdown-enum" => {
                let spec = CHOICES.iter().find(|c| c.key == id).unwrap_or_else(|| panic!("no choice spec {id}"));
                let items: Vec<&str> = row["items"].as_array().expect("items").iter().map(|i| i.as_str().expect("item")).collect();
                assert_eq!(spec.items, items.as_slice(), "{id} items");
                assert_eq!(spec.default, row["default_index"].as_u64().expect("default_index") as usize, "{id} default index");
                assert_eq!(model.choice(id).items(), items.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "{id} model items");
                assert!(spec.available, "{id} is built");
            }
            "dropdown-string" => {
                // output device: the shape only (real device names are this PC's). Lazer: items = ["", ...device names],
                // "" shown as "Default", the config default is "" and the dropdown starts there.
                assert_eq!(id, "output_device");
                assert_eq!(row["first_item"].as_str(), Some(""), "first item is the empty (default) device");
                assert_eq!(row["default"].as_str(), Some(""), "config default");
                assert_eq!(row["default_index"].as_u64(), Some(0));
                let first_text = row["first_item_text"].as_str().expect("first_item_text");
                assert_eq!(model.output_device.items()[0], first_text, "our list starts with lazer's Default entry");
                assert_eq!(model.output_device.get(), 0, "Default is selected");
                assert_eq!(model.output_device.text(), first_text);
            }
            "buttons" => {
                let items: Vec<&str> = row["items"].as_array().expect("items").iter().map(|i| i.as_str().expect("item")).collect();
                match id {
                    // Installation: the open-folder button is built; the change-folder button and its note are not (moving the
                    // library is not a feature here, the button stays out like the oracle panel's disabled one is left out).
                    "installation" => {
                        assert!(has(&texts, caption), "Installation header is in the panel");
                        assert!(has(&texts, items[0]), "{} is built", items[0]);
                        for t in &items[1..] {
                            assert!(!has(&texts, t), "{t} is not built");
                        }
                    }
                    // Quick Actions: no control is built for them (their features are not in this client), so
                    // none of their texts is in the panel. Distinctive texts only (some items are plain words).
                    "quick_actions" => {
                        assert!(!has(&texts, caption), "{caption} is not built");
                        for t in &items {
                            if t.contains("...") {
                                assert!(!has(&texts, t), "{t} is not built");
                            }
                        }
                    }
                    // Maintenance (2026-12-09 decision): the section is built with every header and button text
                    // of lazer’s, each acting only on osu-rs’s own saved/imported data (see
                    // `osu_app::maintenance`). The General section's two buttons are built disabled (no file
                    // selector or latency certifier in this client), as the oracle's panel draws its one.
                    "maintenance" => {
                        assert!(has(&texts, caption), "{caption} header is in the panel");
                        for t in &items {
                            assert!(has(&texts, t), "{t} is in the panel");
                        }
                    }
                    other => panic!("unexpected buttons {other}"),
                }
                continue;
            }
            other => panic!("unexpected control {other} for {id}"),
        }

        if BUILT.contains(&id) {
            assert!(has(&texts, caption), "{id}: caption {caption:?} is in the panel");
        } else if OMITTED.contains(&id) {
            assert!(!has(&texts, caption), "{id}: caption {caption:?} is left out of the panel");
        } else {
            panic!("{id} is in neither BUILT nor OMITTED");
        }
    }
}

#[test]
fn key_binding_rows_match_the_oracle() {
    let Some(g) = golden_json(&root().join("reference/golden/settings-b/settings-b.json")) else { return };
    let model = oracle_model();
    // Ours: the read-only rows (fixed rows and Smoke) in panel order.
    let ours: Vec<(String, String, String, Vec<String>)> = read_only_rows()
        .into_iter()
        .map(|(section, sub, name, bindings)| {
            (section.to_string(), sub.to_string(), name.to_string(), bindings.iter().map(|b| b.to_string()).collect())
        })
        .collect();
    // Lazer's: the same rows from the default bindings, the two hit keys taken out (theirs come from the model below).
    let theirs: Vec<(String, String, String, Vec<String>)> = g["key_bindings"]
        .as_array()
        .expect("key_bindings")
        .iter()
        .filter(|r| !matches!(r["action"].as_str(), Some("LeftButton" | "RightButton")))
        .map(|r| {
            (
                r["section"].as_str().expect("section").to_string(),
                r["subsection"].as_str().expect("subsection").to_string(),
                r["name"].as_str().expect("name").to_string(),
                r["bindings"].as_array().expect("bindings").iter().map(|b| b.as_str().expect("binding").to_string()).collect(),
            )
        })
        .collect();
    assert_eq!(ours, theirs, "the key configuration rows (section, subsection, name, readable bindings)");

    // The hit keys' keyboard defaults: lazer’s first binding of LeftButton/RightButton (Z/X) is the model’s default key.
    // (Lazer's rows also bind the mouse buttons M1/M2; the hit key rows here show and rebind the keyboard key only.)
    let rows = g["key_bindings"].as_array().expect("key_bindings");
    for (action, key) in [("LeftButton", &model.default_keys().0), ("RightButton", &model.default_keys().1)] {
        let r = rows.iter().find(|r| r["action"].as_str() == Some(action)).expect("hit key row");
        assert_eq!(r["section"].as_str(), Some("osu!"));
        assert_eq!(r["subsection"].as_str(), Some(""));
        assert_eq!(r["bindings"][0].as_str(), Some(readable_key(&key.label).as_str()), "{action} default keyboard binding");
    }
}

/// Exclusive audio mode (`docs/PORT-CHECKLIST.md`): what can be proven against the oracle is exactly this —
/// lazer has NO exclusive-mode setting (no row of the golden mentions exclusive mode; its only WASAPI switch
/// is the legacy-audio box, `!FrameworkSetting.AudioUseExperimentalWasapi` with the game default true, proven
/// in `settings_b_rows_match_the_oracle`), and the oracle-model panel (no app extras, as the oracle's own
/// host builds it) shows no such row either. Ours is an app-extras extra: built only with `app_extras`, off
/// by default in the model (the wiring to the app's setting and to the play's exclusive output is tested in
/// osu-app's `lazer_settings` tests).
#[test]
fn exclusive_audio_mode_is_an_osu_rs_extra_not_a_lazer_setting() {
    let Some(g) = golden_json(&root().join("reference/golden/settings-b/settings-b.json")) else { return };
    let rows = g["settings"].as_array().expect("settings");
    for row in rows {
        let dump = row.to_string().to_lowercase();
        assert!(!dump.contains("exclusive"), "lazer has no exclusive-audio row: {row}");
    }
    let legacy = rows.iter().find(|r| r["id"] == "legacy_audio").expect("the legacy WASAPI row");
    assert_eq!(legacy["caption"], "Use legacy audio mode");
    assert_eq!(legacy["default"], false, "the legacy box is off: experimental WASAPI is the default");
    assert_eq!(legacy["experimental_wasapi_default"], true);

    let model = oracle_model();
    assert!(!model.exclusive_audio.get(), "ours is off by default");
    assert!(!model.exclusive_audio.default_value(), "off is also the revert default");

    let Some(without) = panel_texts_with(false) else { return };
    assert!(!has(&without, "Exclusive audio mode"), "the oracle-model panel has no exclusive row");
    let Some(with) = panel_texts_with(true) else { return };
    assert!(has(&with, "Exclusive audio mode"), "the app panel shows osu-rs's own row");
}

/// The replay hit-error readout (`Replay hit error readout (osu-rs extra)`, default on): lazer
/// has no such row (no row of the `settings-b` golden mentions it), and the oracle-model panel
/// (no app extras) shows none either. Ours is an app-extras extra beside the timeline-marks
/// row; the wiring to the app's setting and to the readout beside the playfield is tested in
/// osu-app (`lazer_settings` and the `settings.rs` round trips).
#[test]
fn replay_hit_error_readout_is_an_osu_rs_extra_not_a_lazer_setting() {
    let Some(g) = golden_json(&root().join("reference/golden/settings-b/settings-b.json")) else { return };
    let rows = g["settings"].as_array().expect("settings");
    for row in rows {
        assert!(!row.to_string().to_lowercase().contains("hit error readout"), "lazer has no hit-error readout row: {row}");
    }
    let model = oracle_model();
    assert!(model.flag("replay_hit_error_readout").get(), "ours is on by default");

    let Some(without) = panel_texts_with(false) else { return };
    assert!(!has(&without, "Replay hit error readout (osu-rs extra)"), "the oracle-model panel has no readout row");
    let Some(with) = panel_texts_with(true) else { return };
    assert!(has(&with, "Replay hit error readout (osu-rs extra)"), "the app panel shows osu-rs's own row");
}
