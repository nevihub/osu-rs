//! Presentation Stable plays by the Classic mod's rules (`settings::with_stable_rules`), and the painter that draws a Stable play
//! (the Argon look in the stable painter, or the legacy skin's) draws a Classic play.
//!
//! The judge results of a play started under Stable equal the CL judge goldens of the same replay; a Classic replay through
//! `PlayMode` is drawn at every step without a panic, and the Classic parts of the picture (shake, slider result) exist.

use osu_app::input::{InputFrame, Judging};
use osu_app::play::PlayMode;
use osu_app::playfield::{DrawCtx, Playfield};
use osu_app::skin::Assets;
use osu_core::{load_playable, HitObjectKind, Mods};
use osu_judge::golden::{parse_frames, parse_judge};
use osu_judge::{replay_inputs_at, run_replay_at};
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

fn read_json(p: &Path) -> serde_json::Value {
    let text = std::fs::read_to_string(p).unwrap_or_else(|e| panic!("cannot read {}: {e}", p.display()));
    serde_json::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

/// The mods a Stable play starts with when the player picked none.
fn stable_mods() -> Mods {
    let mut mods = Mods::none();
    osu_app::settings::with_stable_rules(&mut mods, true);
    mods
}

#[test]
fn stable_rules_add_classic_with_lazers_defaults_and_can_be_turned_off() {
    assert_eq!(stable_mods(), Mods::from_codes("CL").unwrap());
    let mut off = Mods::none();
    osu_app::settings::with_stable_rules(&mut off, false);
    assert_eq!(off, Mods::none());
    // a play that has the mod keeps its own settings
    let mut own = Mods::from_codes("CL:ClassicNoteLock=false").unwrap();
    osu_app::settings::with_stable_rules(&mut own, true);
    assert_eq!(own, Mods::from_codes("CL:ClassicNoteLock=false").unwrap());
}

/// The CL goldens: `<map>.CL.<profile>` with its frames, replayed under the mods Stable starts with.
fn cl_cases() -> Vec<(String, String)> {
    let mut cases = Vec::new();
    for entry in std::fs::read_dir(root().join("reference/golden")).unwrap() {
        let file = entry.unwrap().file_name().to_string_lossy().to_string();
        let Some(stem) = file.strip_suffix(".judge.json") else { continue };
        let mut parts = stem.rsplitn(3, '.');
        let (profile, mods, map) = (parts.next().unwrap(), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
        if mods == "CL" {
            cases.push((map.to_string(), profile.to_string()));
        }
    }
    cases.sort();
    assert!(!cases.is_empty(), "no *.CL.*.judge.json goldens");
    cases
}

fn load(map_name: &str, profile: &str) -> (osu_judge::golden::JudgeFile, Vec<osu_judge::ReplayFrame>, Arc<osu_core::PlayableBeatmap>) {
    let golden = root().join("reference/golden");
    let judge = parse_judge(&read_json(&golden.join(format!("{map_name}.CL.{profile}.judge.json")))).unwrap();
    let frames_path = if profile == "auto" { golden.join(format!("{map_name}.CL.autoplay.json")) } else { golden.join(format!("{map_name}.CL.{profile}.frames.json")) };
    let frames = parse_frames(&read_json(&frames_path)).unwrap().frames;
    let bytes = std::fs::read(root().join("reference/maps").join(format!("{map_name}.osu"))).unwrap();
    let map = Arc::new(load_playable(&bytes, &stable_mods()).unwrap());
    (judge, frames, map)
}

#[test]
fn judge_results_under_stable_equal_the_classic_goldens() {
    for (map_name, profile) in cl_cases() {
        let case = format!("{map_name}.CL.{profile}");
        let (judge, frames, map) = load(&map_name, &profile);
        let passes = judge.passes.clone().expect("the judge file records its passes");
        let ours = run_replay_at(Arc::clone(&map), &frames, &passes);
        assert_eq!(ours.judgements.len(), judge.judgements.len(), "{case}: judgement count");
        for (pos, (l, o)) in judge.judgements.iter().zip(&ours.judgements).enumerate() {
            assert!(
                l.index == o.index && l.nested == o.nested && l.result == o.result && l.max_result == o.max_result && (l.time_offset - o.time_offset).abs() <= 1e-6,
                "{case} position {pos}: lazer {:?} {:?} {:?} offset {}, ours {:?} {:?} {:?} offset {}",
                l.index,
                l.nested,
                l.result,
                l.time_offset,
                o.index,
                o.nested,
                o.result,
                o.time_offset
            );
        }
        assert_eq!((ours.score.combo, ours.score.max_combo), (judge.combo, judge.max_combo), "{case}: combo");
        assert!((ours.score.accuracy() - judge.accuracy).abs() < 1e-9, "{case}: accuracy");

        // The app's judging wrapper gives the same totals.
        let mut play = PlayMode::new(Arc::clone(&map));
        for f in replay_inputs_at(&frames, &passes) {
            let input = InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false };
            play.frame(f.time, &input);
        }
        let stats = play.stats(f64::INFINITY);
        assert_eq!((stats.combo, stats.max_combo), (judge.combo, judge.max_combo), "{case}: PlayMode combo");
    }
}

/// Replays a Classic golden through `PlayMode` and draws the play at many moments with the Argon look and with the legacy skin
/// (when there is a GPU and a skin). Returns the play.
fn draw_classic_play(map_name: &str, profile: &str) -> (PlayMode, Arc<osu_core::PlayableBeatmap>) {
    let (judge, frames, map) = load(map_name, profile);
    let passes = judge.passes.clone().unwrap();
    let mut play = PlayMode::new(Arc::clone(&map));
    let mut renderer = pollster::block_on(Renderer::new_offscreen(640, 480, RenderConfig::default())).ok();
    let assets = match renderer.as_mut() {
        Some(r) => Assets::load(r),
        None => Assets::default(),
    };
    let legacy = renderer.as_mut().and_then(|r| match osu_app::legacy::load(r, None) {
        Ok(osu_app::legacy::Selection::Legacy(l)) => Some(l),
        _ => None,
    });
    println!("renderer: {}, legacy skin: {}", renderer.is_some(), legacy.as_ref().map_or("none (Argon look only)".to_string(), |l| l.name.clone()));
    let mut pf_argon = Playfield::new(Arc::clone(&map));
    let mut pf_legacy = Playfield::new(Arc::clone(&map));
    if let Some(l) = &legacy {
        pf_legacy.recolour(l);
    }
    let mut scene = Scene::new();
    let mut drawn = 0usize;
    let inputs = replay_inputs_at(&frames, &passes);
    for (n, f) in inputs.iter().enumerate() {
        let input = InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false };
        play.frame(f.time, &input);
        // draw every 3rd pass: the circles with their early fade, the shake, the slider results on the tails
        if n % 3 != 0 {
            continue;
        }
        scene.clear();
        let ctx = DrawCtx { assets: &assets, judge: &play, legacy: None };
        pf_argon.build_scene(&mut scene, f.time, &ctx);
        drawn += scene.len();
        if let Some(l) = legacy.as_deref() {
            scene.clear();
            let ctx = DrawCtx { assets: &assets, judge: &play, legacy: Some(l) };
            pf_legacy.build_scene(&mut scene, f.time, &ctx);
            drawn += scene.len();
        }
    }
    assert!(drawn > 0, "{map_name}.CL.{profile}: nothing was drawn");
    (play, map)
}

#[test]
fn a_classic_play_draws_with_sliders_and_circles() {
    let (play, map) = draw_classic_play("linear", "mixed");
    assert!(map.objects.iter().any(|o| matches!(o.kind, HitObjectKind::Slider(_))) && map.objects.iter().any(|o| matches!(o.kind, HitObjectKind::Circle)));
    // lazer: ClassicSliderBehaviour: every slider that was played has its own result (shown on its tail)
    let sliders: Vec<usize> = map.objects.iter().enumerate().filter(|(_, o)| matches!(o.kind, HitObjectKind::Slider(_))).map(|(i, _)| i).collect();
    assert!(sliders.iter().all(|&i| play.slider_result(i).is_some()), "a slider without its own result");
}

#[test]
fn a_refused_click_shakes_in_the_note_lock_replay() {
    let (play, map) = draw_classic_play("linear", "notelock");
    let shaken = (0..map.objects.len()).filter(|&i| play.shake_start(i).is_some()).count();
    assert!(shaken > 0, "the note lock replay shook nothing");
}
