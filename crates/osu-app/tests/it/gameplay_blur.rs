//! The settings model and GPU filter parameters against the real DimmableBackground.
use crate::common::golden;
use osu_app::{lazer_settings::apply_change, settings::Settings};
use osu_lazer::settings::model::SettingChange;
use osu_lazer::song_select::background::{BlurAnimation, blur_target, frame_buffer_blur};
use serde_json::json;

#[test]
fn screen_overrides_and_interrupted_blur_fades_match_lazer() {
    let Some(trace) = golden("reference/golden/overlays/gameplay-blur.json") else { return };
    let snapshots = trace["snapshots"].as_array().unwrap();
    assert_eq!(snapshots.len(), 36);
    let (mut settings, mut blur) = (Settings::default(), BlurAnimation::default());
    let mut previous = 0.0;
    for snap in snapshots {
        let number = |key: &str| snap[key].as_f64().unwrap();
        let t = number("time");
        let check = |key: &str, got: f32| {
            let expected = number(key) as f32;
            assert!((got - expected).abs() < 0.0001, "{key} at {t}: expected {expected}, got {got}");
        };
        blur.advance(t - previous);
        previous = t;
        check("sigma", blur.value());
        let (scale, sigma) = frame_buffer_blur(blur.value());
        check("scale", scale);
        check("bufferSigma", sigma);
        apply_change(&mut settings, &SettingChange::Num("blur", number("user")), &[], &[]);
        let target = blur_target(number("screen") as f32, settings.blur, snap["ignore"].as_bool().unwrap());
        check("target", target);
        blur.set_target(target);
    }
}

#[test]
fn gameplay_blur_survives_reload_independently_of_song_select() {
    let defaults = Settings::default();
    let mut settings = Settings { song_select_blur: true, ..defaults.clone() };
    apply_change(&mut settings, &SettingChange::Num("blur", 0.47), &[], &[]);
    let saved = Settings::from_json(&settings.to_json(), &defaults);
    assert_eq!(saved.blur, 0.47);
    assert!(saved.song_select_blur);
    assert_eq!(Settings::from_json(&json!({"background_blur": 2}), &defaults).blur, 1.0);
    assert_eq!(Settings::from_json(&json!({"background_blur": -1}), &defaults).blur, 0.0);
    assert_eq!(Settings::from_json(&json!({}), &saved).blur, saved.blur);
}
