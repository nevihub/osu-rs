//! Menu music and beat sync against the oracle: the `sound-probe` command's pure answers
//! (`tools/lazer-oracle/SoundProbeCommand.cs`, golden `reference/golden/sound-probe/sound-probe.json`,
//! two byte-identical runs) and the `sound-beat` ui-tree target (`SoundBeatTarget.cs`, golden
//! `reference/golden/sound-beat/sound-beat.json`, two fresh runs identical apart from
//! `wall_ms`/`host_time`): four recording `BeatSyncedContainer`s under a fixed provider whose clock
//! pauses, changes rate and seeks (see the target's comment for the schedule, mirrored here).
//!
//! Compared: `MISTIMED_ALLOWANCE`, the timing/effect defaults, `ControlPointInfo.TimingPointAt` /
//! `EffectPointAt` lookups, the intro screens' themed beatmap hash/file and seeya sample,
//! `IntroCircles.TRACK_START_DELAY`, the duck defaults and the low-pass maximum; and every beat the
//! four containers fire (time, beat index, timing and effect points, time since/until the beat,
//! amplitudes) over 9000 ms in 4 ms steps. Not compared: `restart_cutoff` in the probe (lazer's
//! previous-track restart point; osu-rs has no previous-track shortcut yet) and the next track's
//! random choice itself (the app's permutation is its own; only the constants it uses are lazer's).

use osu_lazer::main_menu::beat::{Amplitudes, BeatSource, BeatSynced, EffectPoint, TimingPoint, MISTIMED_ALLOWANCE};
use osu_lazer::main_menu::intro::TRACK_START_DELAY;
use osu_lazer::main_menu::intro_any::IntroKind;
use osu_lazer::track_audio::{DuckParameters, MAX_LOWPASS_CUTOFF};
use serde_json::Value;

use crate::common::root;

fn probe_golden() -> Option<Value> {
    std::fs::read_to_string(root().join("reference/golden/sound-probe/sound-probe.json")).ok().map(|t| serde_json::from_str(&t).expect("golden json"))
}

fn timing_points() -> Vec<TimingPoint> {
    vec![
        TimingPoint { id: 1, time: 1000.0, beat_length: 500.0, numerator: 3, omit_first_bar_line: false },
        TimingPoint { id: 2, time: 3000.0, beat_length: 400.0, numerator: 4, omit_first_bar_line: true },
        TimingPoint { id: 3, time: 5200.0, beat_length: 30.0, numerator: 2, omit_first_bar_line: false },
    ]
}

fn effect_points() -> Vec<EffectPoint> {
    vec![
        EffectPoint { time: 0.0, kiai: false },
        EffectPoint { time: 1500.0, kiai: true },
        EffectPoint { time: 2600.0, kiai: false },
        EffectPoint { time: 3400.0, kiai: true },
        EffectPoint { time: 6000.0, kiai: false },
    ]
}

fn f(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or_else(|| panic!("{key}"))
}

#[test]
fn beat_defaults_and_control_point_lookups_match_the_oracle_probe() {
    let Some(gold) = probe_golden() else {
        skipped!("no golden reference/golden/sound-probe/sound-probe.json");
        return;
    };
    let probes = gold["probes"].as_array().expect("probes");
    let mut seen = std::collections::HashSet::new();
    for p in probes {
        let name = p["name"].as_str().expect("name");
        seen.insert(name.to_string());
        match name {
            "mistimed_allowance" => assert_eq!(f(p, "value"), MISTIMED_ALLOWANCE, "MISTIMED_ALLOWANCE"),
            "timing_default" => {
                let d = TimingPoint::DEFAULT;
                assert_eq!(f(p, "time"), d.time);
                assert_eq!(f(p, "beat_length"), d.beat_length);
                assert_eq!(f(p, "numerator"), d.numerator as f64);
                assert_eq!(p["omit_first_bar_line"].as_bool(), Some(d.omit_first_bar_line));
                assert_eq!(f(p, "default_beat_length"), d.beat_length, "DEFAULT_BEAT_LENGTH is the default's beat length (1000)");
            }
            "effect_default" => {
                let d = EffectPoint::DEFAULT;
                assert_eq!(f(p, "time"), d.time, "EffectControlPoint.DEFAULT.Time");
                assert_eq!(p["kiai"].as_bool(), Some(d.kiai));
            }
            "timing_at" => {
                let src = BeatSource { timing_points: Some(timing_points()), ..Default::default() };
                let got = src.timing_point_at(f(p, "time")).expect("a point");
                assert_eq!(f(p, "point_time"), got.time, "timing_at {}", f(p, "time"));
                assert_eq!(f(p, "beat_length"), got.beat_length);
                assert_eq!(f(p, "numerator"), got.numerator as f64);
                assert_eq!(p["omit_first_bar_line"].as_bool(), Some(got.omit_first_bar_line));
            }
            "effect_at" => {
                let src = BeatSource { effect_points: Some(effect_points()), ..Default::default() };
                let got = src.effect_point_at(f(p, "time")).expect("a point");
                assert_eq!(f(p, "point_time"), got.time, "effect_at {}", f(p, "time"));
                assert_eq!(p["kiai"].as_bool(), Some(got.kiai));
            }
            "empty_at" => {
                let src = BeatSource { timing_points: Some(Vec::new()), effect_points: Some(Vec::new()), ..Default::default() };
                // lazer: an empty info's TimingPointAt is the DEFAULT; ours answers None and BeatSynced falls back to it.
                assert!(src.timing_point_at(f(p, "time")).is_none(), "empty timing points");
                let d = TimingPoint::DEFAULT;
                assert_eq!(f(p, "timing_time"), d.time);
                assert_eq!(f(p, "beat_length"), d.beat_length);
                assert_eq!(f(p, "numerator"), d.numerator as f64);
                assert_eq!(p["omit_first_bar_line"].as_bool(), Some(d.omit_first_bar_line));
                let e = src.effect_point_at(f(p, "time")).expect("the default effect point");
                assert_eq!(f(p, "effect_time"), e.time);
                assert_eq!(p["kiai"].as_bool(), Some(e.kiai));
            }
            "intro" => {
                let kind = match p["kind"].as_str().expect("kind") {
                    "circles" => IntroKind::Circles,
                    "welcome" => IntroKind::Welcome,
                    "triangles" => IntroKind::Triangles,
                    other => panic!("intro kind {other}"),
                };
                assert_eq!(p["beatmap_hash"].as_str(), Some(kind.beatmap_hash()), "{kind:?} hash");
                assert_eq!(p["beatmap_file"].as_str(), Some(kind.beatmap_file()), "{kind:?} file");
                assert_eq!(p["seeya_sample"].as_str(), Some(kind.seeya_sample()), "{kind:?} seeya");
            }
            "track_start_delay" => assert_eq!(f(p, "value"), TRACK_START_DELAY),
            "music_constants" => {
                // `delay_before_fade` and `restart_cutoff` are lazer's MusicController constants;
                // ours has no previous-track shortcut, so the cutoff is not compared (see the module note).
                assert_eq!(f(p, "delay_before_fade"), 30.0, "MusicController.DELAY_BEFORE_FADE (lazer value; ours is the same constant in menu_screen)");
                assert_eq!(f(p, "max_lowpass_cutoff"), MAX_LOWPASS_CUTOFF as f64);
                let duck = DuckParameters::default();
                assert_eq!(f(p, "duck_duration"), duck.duck_duration);
                assert_eq!(f(p, "duck_volume_to"), duck.duck_volume_to);
                assert_eq!(f(p, "duck_cutoff_to"), duck.duck_cutoff_to as f64);
                assert_eq!(p["duck_easing"].as_str(), Some(format!("{:?}", duck.duck_easing).as_str()));
                assert_eq!(f(p, "restore_duration"), duck.restore_duration);
                assert_eq!(p["restore_easing"].as_str(), Some(format!("{:?}", duck.restore_easing).as_str()));
            }
            other => panic!("unknown probe {other}"),
        }
    }
    for want in ["mistimed_allowance", "timing_default", "effect_default", "timing_at", "effect_at", "empty_at", "intro", "track_start_delay", "music_constants"] {
        assert!(seen.contains(want), "probe {want} missing from the golden");
    }
}

/// The provider clock of the `sound-beat` target at host time `t` (mirrors `SoundBeatTarget.cs`).
fn provider_at(t: f64) -> (bool, f64, f64) {
    let running = !(6000.0..7000.0).contains(&t);
    let rate = if (7000.0..8000.0).contains(&t) { 2.0 } else { 1.0 };
    let time = if t >= 8000.0 { t + 250.0 } else { t };
    (running, rate, time)
}

struct Container {
    label: &'static str,
    beat: BeatSynced,
}

#[test]
fn beat_containers_fire_like_the_oracle() {
    let path = root().join("reference/golden/sound-beat/sound-beat.json");
    let Ok(text) = std::fs::read_to_string(&path) else {
        skipped!("no golden reference/golden/sound-beat/sound-beat.json");
        return;
    };
    let gold: Value = serde_json::from_str(&text).expect("golden json");
    let snaps = gold["snapshots"].as_array().expect("snapshots");
    // The containers' own clocks run with the host steps from 0 (the paused branch reads them).
    assert_eq!(snaps[0]["own_clock"].as_array().expect("own_clock"), &vec![Value::from(0), Value::from(0), Value::from(0), Value::from(0)], "own clock at t=0");
    let theirs = &snaps[snaps.len() - 1]["sound_beats"];

    let mut containers = vec![
        Container { label: "plain", beat: BeatSynced::new(0.0) },
        Container { label: "early60", beat: BeatSynced::new(60.0) },
        Container { label: "divisor2", beat: { let mut b = BeatSynced::new(0.0); b.divisor = 2; b.minimum_beat_length = 200.0; b } },
        Container { label: "strict", beat: { let mut b = BeatSynced::new(0.0); b.allow_mistimed_event_firing = false; b } },
    ];
    let mut ours: std::collections::HashMap<&'static str, Vec<Value>> = containers.iter().map(|c| (c.label, Vec::new())).collect();

    let mut t = 0.0;
    while t <= 9000.0 {
        let (running, rate, time) = provider_at(t);
        let src = BeatSource {
            clock_running: running,
            clock_time: time,
            clock_rate: rate,
            timing_points: Some(timing_points()),
            effect_points: Some(effect_points()),
            amplitudes: Amplitudes { maximum: 0.85, left: 0.85, right: 0.05 },
            frequency_amplitudes: Vec::new(),
        };
        for c in &mut containers {
            if let Some(b) = c.beat.update(&src, t, 1.0) {
                ours.get_mut(c.label).expect("label").push(serde_json::json!({
                    "t": t,
                    "beat": b.beat_index,
                    "timing_time": b.timing.time,
                    "beat_length": b.timing.beat_length,
                    "numerator": b.timing.numerator,
                    "omit_first_bar_line": b.timing.omit_first_bar_line,
                    "effect_time": b.effect.time,
                    "kiai": b.effect.kiai,
                    "since_last": c.beat.time_since_last_beat,
                    "until_next": c.beat.time_until_next_beat,
                    "amp_max": f64::from(b.amplitudes.maximum),
                    "amp_left": f64::from(b.amplitudes.left),
                    "amp_right": f64::from(b.amplitudes.right),
                }));
            }
        }
        t += 4.0;
    }

    let mut worst = 0.0f64;
    for c in &containers {
        let want = theirs[c.label].as_array().unwrap_or_else(|| panic!("golden beats for {}", c.label));
        let have = &ours[c.label];
        assert_eq!(have.len(), want.len(), "{}: beat count (ours {} vs lazer {})", c.label, have.len(), want.len());
        for (h, w) in have.iter().zip(want) {
            let num = |v: &Value, key: &str| v[key].as_f64().unwrap_or_else(|| panic!("{key}"));
            assert_eq!(num(h, "t"), num(w, "t"), "{} beat time", c.label);
            assert_eq!(h["beat"].as_i64(), w["beat"].as_i64(), "{} beat index at {:?}", c.label, h["t"]);
            assert_eq!(num(h, "timing_time"), num(w, "timing_time"), "{} timing point at {:?}", c.label, h["t"]);
            assert_eq!(num(h, "beat_length"), num(w, "beat_length"), "{} beat length at {:?}", c.label, h["t"]);
            assert_eq!(h["numerator"].as_i64(), w["numerator"].as_i64(), "{} numerator at {:?}", c.label, h["t"]);
            assert_eq!(h["omit_first_bar_line"], w["omit_first_bar_line"], "{} omit-first-bar-line at {:?}", c.label, h["t"]);
            assert_eq!(num(h, "effect_time"), num(w, "effect_time"), "{} effect point at {:?}", c.label, h["t"]);
            assert_eq!(h["kiai"], w["kiai"], "{} kiai at {:?}", c.label, h["t"]);
            for key in ["since_last", "until_next", "amp_max", "amp_left", "amp_right"] {
                let d = (h[key].as_f64().expect(key) - w[key].as_f64().expect(key)).abs();
                worst = worst.max(d);
                assert!(d <= 1e-9, "{} {key} at {:?}: ours {:?}, lazer {:?}", c.label, h["t"], h[key], w[key]);
            }
        }
        eprintln!("sound-beat {}: {} beats match", c.label, want.len());
    }
    eprintln!("sound-beat: worst float difference {worst:e}");
}
