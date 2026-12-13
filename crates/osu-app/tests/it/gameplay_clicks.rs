//! From the live setting through the timed input path to the actions seen in a recording.
use crate::common::{golden, map_bytes};
use osu_app::input::{InputFrame, Judging};
use osu_app::lazer_settings::apply_change;
use osu_app::play::PlayMode;
use osu_app::settings::Settings;
use osu_app::timed::{Button, Feeder, InputKind, TimedInput};
use osu_core::{Mods, load_playable};
use osu_lazer::settings::model::SettingChange;
use std::sync::Arc;

#[test]
fn disabling_clicks_preserves_held_actions_and_accepts_their_releases_like_lazer() {
    let Some(trace) = golden("reference/golden/overlays/gameplay-clicks.json") else { return };
    let map = load_playable(&map_bytes("linear"), &Mods::none()).unwrap();
    let mut play = PlayMode::new(Arc::new(map));
    let (mut feeder, mut input) = (Feeder::new(), InputFrame::default());
    let mut settings = Settings::default();
    let snapshots = trace["snapshots"].as_array().unwrap();
    assert_eq!(snapshots.len(), 25);
    for snap in snapshots {
        let t = snap["time"].as_f64().unwrap();
        let event = &snap["input"];
        let disabled = event["disabled"].as_bool().unwrap();
        apply_change(&mut settings, &SettingChange::DisableMouseButtons(disabled), &[], &[]);
        if let Some(name) = event["button"].as_str() {
            let button = match name {
                "left" => Button::MouseLeft,
                "right" => Button::MouseRight,
                "z" => Button::Z,
                "x" => Button::X,
                _ => panic!("unknown input {name}"),
            };
            let kind = InputKind::Button { button, down: event["down"].as_bool().unwrap() };
            let ev = TimedInput { time_ms: t, kind, stamp_qpc: 0 };
            feeder.event(&mut play, &mut input, &ev, !settings.disable_mouse_buttons);
        }
        feeder.frame(&mut play, &input, t);
        let frames = play.recorded_frames().unwrap();
        let last = frames.last().unwrap();
        assert_eq!(last.time, t);
        let expected = [snap["left"].as_bool().unwrap(), snap["right"].as_bool().unwrap()];
        assert_eq!([last.left, last.right], expected, "at {t} ms, event {event}");
    }
}
