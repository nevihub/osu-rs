//! "Always play first combo break sound" (`OsuSetting.AlwaysPlayFirstComboBreak`) against lazer's `ComboEffects`: the oracle's `ui-tree fail` (a live play
//! of `linear.osu`, Argon skin) with `script.json` (the pointer on the first slider's head, a click at its time hits it so the combo is 1, the key goes up
//! at once so the slider's first repeat is missed and the combo goes back to 0), once per setting value (goldens `reference/golden/combo-break/{on,off}.json`,
//! two oracle runs agreed on the sample trace). With the setting on lazer plays `Gameplay/Argon/combobreak` once, at the break; with it off, a combo of 1
//! is below `ComboEffects`' 20 and nothing plays. Ours plays the same play through `PlayMode` and its sound director.
//! The host clock of the oracle's play runs 256 ms ahead of its gameplay clock (the snapshots' `gameplay_time`).
//! Capture: `ui-tree fail --only-present --max-depth 1 --step-ms 4 --skin argon --size 1920x1080 --map reference/maps/linear.osu --times
//! 6100,6500,7000,7500,8500 --script reference/golden/combo-break/script.json --setting AlwaysPlayFirstComboBreak=on|off`.

use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::sounds::plan::{self, CueKind, PlanSettings, SkinLayers};
use osu_app::sounds::{SoundEvent, TimedSound};
use osu_core::{load_playable, Mods};
use osu_skin::{FileSet, Skin, SkinOptions};
use std::sync::Arc;

use crate::common::{map_bytes, read_json, root};

/// The host clock of the oracle's play against its gameplay clock.
const HOST_AHEAD_MS: f64 = 256.0;

/// The gameplay times of the `combobreak` samples in a golden's trace.
fn golden_breaks(name: &str) -> Option<Vec<f64>> {
    let p = root().join(format!("reference/golden/combo-break/{name}.json"));
    if !p.exists() {
        skipped!("{} is missing (see this file's header)", p.display());
        return None;
    }
    let g = read_json(&p);
    Some(
        g["trace"]
            .as_array()
            .expect("trace")
            .iter()
            .filter(|e| e["kind"] == "sample" && e["name"].as_str().is_some_and(|n| n.ends_with("combobreak")))
            .map(|e| e["t"].as_f64().expect("t") - HOST_AHEAD_MS)
            .collect(),
    )
}

/// Ours: the same play with the setting as given; the map times at which the combo break cue is shot.
fn ours_breaks(always_first: bool) -> Option<Vec<f64>> {
    let samples_path = root().join("reference/golden/linear.NM.samples.json");
    if !samples_path.exists() {
        skipped!("{} is missing", samples_path.display());
        return None;
    }
    let map = Arc::new(load_playable(&map_bytes("linear"), &Mods::none()).unwrap());
    let mut files = FileSet::new();
    for n in crate::appfix::skin_names(&read_json(&samples_path)) {
        files.insert_memory(&format!("{n}.wav"), n.clone().into_bytes());
    }
    let layers = SkinLayers { beatmap: None, user: Some(Skin::from_files("test", files, SkinOptions::default()).unwrap()), ..Default::default() };
    let plan = Arc::new(plan::build(&map, &layers, PlanSettings { hitsound: 0.8, effect: 0.9, positional: 0.2, always_play_first_combo_break: always_first }).unwrap());
    let breaks: Vec<u32> = plan.cues.iter().enumerate().filter(|(_, c)| c.kind == CueKind::ComboBreak).map(|(i, _)| i as u32).collect();
    assert_eq!(breaks.len(), 1, "one combo break cue");
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(plan);
    // the first slider's head (130, 231) at 6016: the key goes down at its time and up 24 ms later; the pointer stays
    let (head_x, head_y) = (130.0, 231.0);
    let input = |t: f64| InputFrame { cursor: [head_x, head_y], mouse_seen: true, z: (6016.0..6040.0).contains(&t), ..InputFrame::default() };
    let mut out: Vec<TimedSound> = Vec::new();
    let mut t = 5000.0;
    while t < 7000.0 {
        t += 4.0;
        play.frame(t, &input(t));
        play.take_sounds(&mut out);
    }
    Some(out.iter().filter(|e| matches!(e.event, SoundEvent::Shot { cue } if breaks.contains(&cue))).map(|e| e.time).collect())
}

#[test]
fn the_first_combo_break_sounds_only_with_the_setting_on_as_in_lazer() {
    let (Some(on), Some(off)) = (golden_breaks("on"), golden_breaks("off")) else { return };
    assert_eq!(on.len(), 1, "lazer with the setting on plays the combo break once: {on:?}");
    assert!(off.is_empty(), "lazer with the setting off plays nothing for a combo of 1: {off:?}");
    let Some(ours_on) = ours_breaks(true) else { return };
    let Some(ours_off) = ours_breaks(false) else { return };
    assert_eq!(ours_on.len(), 1, "ours with the setting on: {ours_on:?} against lazer's {on:?}");
    assert!((ours_on[0] - on[0]).abs() <= 8.0, "ours with the setting on plays at {} against lazer's {}", ours_on[0], on[0]);
    assert!(ours_off.is_empty(), "ours with the setting off: {ours_off:?}");
}
