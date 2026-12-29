//! A play's input, saved as a `.osr` and played back, gives the judgements of the play.
//!
//! A golden replay's passes drive `PlayMode` as a live play would (`PlayMode` keeps the input as replay frames). Those frames are written the
//! way the score saver writes them (`replays::osr_of`), read back, and judged by lazer's frame-stability replay judge (`run_replay`, the judge
//! the replay player uses): its hit events are the live play's, with the little difference lazer's own 60 Hz recording makes (a result that
//! changes at most for one object in two hundred, and no offset more than one recorded frame apart).

use osu_app::input::{InputFrame, Judging};
use osu_app::mod_extras::ModExtras;
use osu_app::play::PlayMode;
use osu_core::{load_playable, Mods};
use osu_judge::golden::{parse_frames, parse_judge};
use osu_judge::{hit_events, run_replay};
use osu_replay::{early_version_offset, Osr};
use std::sync::Arc;
use crate::common::{read_json, root};

fn input_of(f: &osu_judge::ReplayFrame) -> InputFrame {
    InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false }
}

fn record(md5: &str, mods: &[&str], rate: f64) -> osu_app::scores::ScoreRecord {
    osu_app::scores::ScoreRecord {
        md5: md5.into(),
        set_id: None,
        title: "t".into(),
        difficulty: "d".into(),
        date_ms: 1_796_364_000_000,
        score: 0,
        accuracy: 1.0,
        max_combo: 0,
        great: 0,
        ok: 0,
        meh: 0,
        miss: 0,
        tick_hit: 0,
        tick_miss: 0,
        tail_hit: 0,
        tail_miss: 0,
        max_basic: 0,
        max_tick: 0,
        max_tail: 0,
        mods: mods.iter().map(|m| m.to_string()).collect(),
        mod_specs: Vec::new(),
        rate,
        offset_fixed_ms: 0.0,
        offset_beatmap_ms: 0.0,
        offset_extra_ms: 0.0,
        passed: true,
        rank: "A".into(),
        unstable_rate: None,
        hit_errors: Vec::new(),
        hit_results: Vec::new(),
        spinner: Default::default(),
    }
}

fn check(map_name: &str, mods: &str, profile: &str) {
    let golden = root().join("reference/golden");
    let judge = parse_judge(&read_json(&golden.join(format!("{map_name}.{mods}.{profile}.judge.json")))).unwrap();
    let frames = parse_frames(&read_json(&golden.join(format!("{map_name}.{mods}.{profile}.frames.json")))).unwrap().frames;
    let bytes = std::fs::read(root().join("reference/maps").join(format!("{map_name}.osu"))).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::from_codes(&judge.mods).unwrap()).unwrap());
    let name = format!("{map_name}.{mods}.{profile}");

    // the live play
    let mut play = PlayMode::new(Arc::clone(&map));
    // a host that polls the mouse every millisecond: the replay's cursor (linear between its frames) and its buttons (held from the last frame)
    let (first, last) = (frames[0].time.ceil() as i64, frames.last().unwrap().time.floor() as i64);
    let mut k = 0;
    for t in first..=last {
        let t = t as f64;
        while k + 1 < frames.len() && frames[k + 1].time <= t {
            k += 1;
        }
        let (a, b) = (frames[k], frames[(k + 1).min(frames.len() - 1)]);
        let u = if b.time > a.time { ((t - a.time) / (b.time - a.time)).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let sample = osu_judge::ReplayFrame { time: t, x: a.x + (b.x - a.x) * u, y: a.y + (b.y - a.y) * u, left: a.left, right: a.right };
        play.frame(t, &input_of(&sample));
    }
    let live = play.snapshot().expect("a summary").hit_events;
    let recorded = play.recorded_frames().expect("a live play records its input");
    assert!(!recorded.is_empty() && recorded.len() > 1, "{name}: {} frames", recorded.len());

    // the file
    let rec = record(&"b".repeat(32), if mods == "NM" { &[] } else { &["EZ"] }, 1.0);
    let osr = osu_app::replays::osr_of(&rec, &recorded, map.format_version);
    let osr = Osr::decode(&osr.encode().unwrap()).unwrap();
    let again = osr.frames(early_version_offset(map.format_version));
    assert_eq!(again.len(), recorded.len(), "{name}: frame count after the file");

    // played back
    let outcome = run_replay(Arc::clone(&map), &again);
    let replayed = hit_events(&map, &outcome.judgements);
    assert_eq!(replayed.len(), live.len(), "{name}: hit event count");
    // lazer records 60 frames a second, so a replay is not the live play to the last digit (a pass of the replay lands on a frame, a live
    // pass on a host frame): the results are the play's and every offset is within one recorded frame
    let (mut other_result, mut worst) = (0, 0.0f64);
    for (i, (r, l)) in replayed.iter().zip(live.iter()).enumerate() {
        if r.result != l.result {
            other_result += 1;
            eprintln!("{name}: hit event {i}: {:?} replayed, {:?} live (offsets {:.1} / {:.1})", r.result, l.result, r.time_offset, l.time_offset);
        }
        if r.result == l.result {
            worst = worst.max((r.time_offset - l.time_offset).abs());
        }
    }
    assert!(worst <= 1000.0 / 60.0 + 1e-6, "{name}: an offset is {worst:.2} ms off");
    assert!(other_result * 200 <= live.len(), "{name}: {other_result} of {} results differ", live.len());
    println!("{name}: {} frames -> {} saved frames -> {} hit events, {other_result} with another result, worst offset {worst:.2} ms", frames.len(), recorded.len(), live.len());
}

#[test]
fn a_saved_replay_judges_as_the_play_did() {
    check("catmull", "NM", "mixed");
    check("repeat_sliders", "EZ", "mixed");
    check("old_v5", "NM", "mixed");
}

/// SplitMix64 with fixed seeds: every generated case below is reproducible from the seed printed
/// in its assertion.
#[derive(Clone)]
struct RoundtripRng(u64);

impl RoundtripRng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// A valid custom-mod setup built through the same split/parse path a live play uses for `--mods`,
/// with settings-bearing mods (speed/pitch, Difficulty Adjust overrides including extended limits,
/// Random, Mirror, Classic, Flashlight, Hidden only-fade, Accuracy Challenge, Easy retries,
/// Target Practice), plus fail/blinds/cinema/assist extras that are compatible with it.
fn generated_custom_mods(seed: u64) -> (Mods, ModExtras) {
    let mut rng = RoundtripRng::new(seed ^ 0xC057_0A11_0000_0001);
    let mut parts: Vec<String> = Vec::new();
    match rng.below(9) {
        0 => {}
        1 => parts.push("DT".into()),
        2 => {
            let speed = ["1.25", "1.5", "1.8"][rng.below(3) as usize];
            parts.push(format!("DT:SpeedChange={speed}"));
        }
        3 => {
            let speed = ["1.25", "1.5", "1.8"][rng.below(3) as usize];
            parts.push(format!("DT:SpeedChange={speed};AdjustPitch=true"));
        }
        4 => parts.push("HT".into()),
        5 => {
            let speed = ["0.75", "0.8"][rng.below(2) as usize];
            parts.push(format!("HT:SpeedChange={speed}"));
        }
        6 => {
            let speed = ["0.75", "0.8"][rng.below(2) as usize];
            parts.push(format!("HT:SpeedChange={speed};AdjustPitch=true"));
        }
        7 => {
            let speed = ["1.25", "1.5", "1.8"][rng.below(3) as usize];
            parts.push(format!("NC:SpeedChange={speed}"));
        }
        _ => {
            let speed = ["0.75", "0.8"][rng.below(2) as usize];
            parts.push(format!("DC:SpeedChange={speed}"));
        }
    }
    let mode = rng.below(4);
    let allow_overrides = mode == 0;
    match mode {
        1 => parts.push(format!("EZ:Retries={}", rng.below(11))),
        2 => parts.push("HR".into()),
        3 => parts.push(format!("TP:Seed={};Metronome={}", rng.below(2000), rng.chance(50))),
        _ => {}
    }
    let hd = rng.chance(45);
    let only_fade = hd && rng.chance(50);
    if hd {
        parts.push(if only_fade { "HD:OnlyFadeApproachCircles=true".into() } else { "HD".into() });
    }
    if !hd && mode != 3 && rng.chance(30) {
        parts.push("TC".into());
    }
    if rng.chance(35) {
        let size = ["0.5", "0.8", "1.0", "1.5", "2.0"][rng.below(5) as usize];
        let delay = ["120", "240", "360", "600", "1200"][rng.below(5) as usize];
        let combo = rng.chance(50);
        parts.push(format!("FL:SizeMultiplier={size};ComboBasedSize={combo};FollowDelay={delay}"));
    }
    let cl = rng.chance(40);
    if cl {
        parts.push(format!(
            "CL:NoSliderHeadAccuracy={};ClassicNoteLock={};AlwaysPlayTailSample={};FadeHitCircleEarly={};ClassicHealth={}",
            rng.chance(50),
            rng.chance(50),
            rng.chance(50),
            rng.chance(50),
            rng.chance(50)
        ));
    }
    if mode != 3 && rng.chance(35) {
        let sharp = ["1", "4.5", "7", "10"][rng.below(4) as usize];
        parts.push(format!("RD:Seed={};AngleSharpness={sharp}", rng.below(5000)));
    }
    if mode != 2 && rng.chance(35) {
        let reflection = ["Horizontal", "Vertical", "Both"][rng.below(3) as usize];
        parts.push(format!("MR:Reflection={reflection}"));
    }
    let ac = mode != 1 && rng.chance(30);
    if ac {
        let accuracy = ["0.6", "0.87", "0.95", "0.999"][rng.below(4) as usize];
        let judge = ["MaximumAchievable", "Standard", "0", "1"][rng.below(4) as usize];
        parts.push(format!("AC:MinimumAccuracy={accuracy};AccuracyJudgeMode={judge};Restart={}", rng.chance(50)));
    }
    match rng.below(4) {
        1 => parts.push("NF".into()),
        2 => parts.push("SD".into()),
        3 if !ac => parts.push("PF".into()),
        _ => {}
    }
    if rng.chance(25) {
        parts.push("BL".into());
    }
    if rng.chance(20) {
        parts.push("CN".into());
    }
    match rng.below(7) {
        1 if !cl => parts.push("ST".into()),
        2 => parts.push("RX".into()),
        3 => parts.push("AP".into()),
        4 => parts.push("SO".into()),
        5 => parts.push(if rng.chance(50) { "AL".into() } else { "SG".into() }),
        _ => {}
    }
    let code = parts.join("+");
    let (core, extras) = ModExtras::split_codes(&code).unwrap_or_else(|e| panic!("seed {seed}: generated mod codes {code:?}: {e}"));
    let mut mods = Mods::from_codes(&core).unwrap_or_else(|e| panic!("seed {seed}: core {core:?} from {code:?}: {e}"));
    extras.apply_score_flags(&mut mods);
    if allow_overrides && rng.chance(75) {
        let mask = 1 + rng.below(15);
        for (i, name) in ["CS", "AR", "OD", "HP"].iter().enumerate() {
            if mask & (1u64 << i) == 0 {
                continue;
            }
            let text = match *name {
                "CS" => ["2.0", "5.5", "10.0", "11.0"][rng.below(4) as usize],
                "AR" => ["0.0", "5.0", "9.3", "10.5", "-5.0"][rng.below(5) as usize],
                "OD" => ["3.0", "8.0", "9.7", "10.0"][rng.below(4) as usize],
                _ => ["4.0", "6.5", "10.0", "11.0"][rng.below(4) as usize],
            };
            let value: f32 = text.parse().expect("a one-decimal override");
            match *name {
                "CS" => mods.overrides.cs = Some(value),
                "AR" => mods.overrides.ar = Some(value),
                "OD" => mods.overrides.od = Some(value),
                _ => mods.overrides.hp = Some(value),
            }
        }
    }
    mods.check().unwrap_or_else(|e| panic!("seed {seed}: generated mods {code:?} overrides {:?}: {e}", mods.overrides));
    (mods, extras)
}

/// The mod list a live play saves (`score_record`): the play's codes and the Difficulty Adjust
/// overrides as `CS5.0` / `AR9.3`, with settings in `mod_specs_of`.
fn exported_mod_codes(mods: &Mods, extras: &ModExtras) -> Vec<String> {
    let mut codes: Vec<String> = extras.play_codes(mods).into_iter().map(str::to_string).collect();
    for (name, value) in [("CS", mods.overrides.cs), ("AR", mods.overrides.ar), ("OD", mods.overrides.od), ("HP", mods.overrides.hp)] {
        if let Some(value) = value {
            codes.push(format!("{name}{value:.1}"));
        }
    }
    codes
}

fn generated_frames(rng: &mut RoundtripRng) -> Vec<osu_judge::ReplayFrame> {
    let count = 3 + rng.below(5) as usize;
    let mut frames = Vec::new();
    let mut t = 1000.0;
    for _ in 0..count {
        frames.push(osu_judge::ReplayFrame {
            time: t,
            x: rng.below(513) as f32,
            y: rng.below(385) as f32,
            left: rng.chance(50),
            right: rng.chance(50),
        });
        t += 1.0 + rng.below(80) as f64;
    }
    frames
}

/// Bounded property over twelve fixed seeds: custom mods and their settings exported through the
/// score record line and `replays::osr_of`, encoded/decoded as a `.osr`, come back as the same
/// `setup_of` mods and extras; frames round-trip with the map version's early-version offset; and
/// difficulty overrides become a `DA` API mod rather than leaking as acronyms.
#[test]
fn generated_custom_mod_exports_round_trip() {
    for seed in [1u64, 2, 3, 5, 8, 13, 21, 34, 55, 89, 144, 233] {
        let (mods, extras) = generated_custom_mods(seed);
        let mut rng = RoundtripRng::new(seed ^ 0xE470_0000_0000_0001);
        let frames = generated_frames(&mut rng);
        let format_version = if rng.chance(25) { 4 } else { 14 };
        let mut rec = record(&format!("{seed:032x}"), &[], mods.rate);
        rec.mods = exported_mod_codes(&mods, &extras);
        rec.mod_specs = osu_app::scores::mod_specs_of(&mods, extras.only_fade_approach_circles, extras.adjust_pitch);
        let line = rec.to_line();
        let rec_back = osu_app::scores::ScoreRecord::from_line(&line).unwrap_or_else(|| panic!("seed {seed}: score line {line:?}"));
        assert_eq!(
            (rec_back.mods.clone(), rec_back.mod_specs.clone(), rec_back.rate),
            (rec.mods.clone(), rec.mod_specs.clone(), rec.rate),
            "seed {seed}: the score record line keeps the custom mods and rate"
        );
        let osr = osu_app::replays::osr_of(&rec_back, &frames, format_version);
        if let Some(info) = &osr.info {
            assert!(
                info.mods.iter().all(|m| !matches!(m.acronym.as_str(), "AR" | "CS" | "OD" | "HP")),
                "seed {seed}: an override leaked as an API mod: {:?}",
                info.mods
            );
        }
        let again = Osr::decode(&osr.encode().unwrap()).unwrap_or_else(|e| panic!("seed {seed}: decode: {e}"));
        assert_eq!(again.frames(early_version_offset(format_version)), frames, "seed {seed}: frames after the file");
        let got = osu_app::replays::setup_of(&again).unwrap_or_else(|e| panic!("seed {seed}: setup from {:?} specs {:?}: {e}", rec_back.mods, rec_back.mod_specs));
        assert_eq!(got.mods, mods, "seed {seed}: mods after export (codes {:?}, specs {:?})", rec_back.mods, rec_back.mod_specs);
        assert_eq!(got.extras, extras, "seed {seed}: extras after export (codes {:?}, specs {:?})", rec_back.mods, rec_back.mod_specs);
    }
}
