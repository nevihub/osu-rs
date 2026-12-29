//! `--fixture <folder>`: a gameplay fixture run, our side of lazer's `ui-tree player` oracle target.
//!
//! The oracle (tools/lazer-oracle, `UiTreeCommand.cs`) hosts lazer's `Player` on a fixed 4 ms game clock, plays the
//! map's autoplay replay (`OsuModAutoplay`), and at each requested time writes the drawable tree, a PNG of the frame
//! and (with `--trace`) every sample played. This runs the same play on our code with no window and no sound device:
//!
//! - time is *gameplay time* (the map clock of `Snapshot.gameplay_time`). The oracle's own clock `time` runs 256 ms
//!   ahead for a map whose clock starts at 0 (`player.GameplayClockContainer` starts 64 frames after the screen
//!   settled); `ui_compare`-side scripts pair by `gameplay_time`, so a requested time here is a gameplay time.
//! - the clock moves in steps of [`STEP_MS`] from the lead-in start (a wanted time off that grid gets a step of its
//!   own); each step is one host frame of lazer's frame stability: the replay's passes up to it run through the judge
//!   (a pass for each replay frame met and a last one at the step, the cursor interpolated, see
//!   [`crate::offscreen::Replay::advance`]), and the sounds the director raised are collected. A sound's trace time is
//!   the step it was raised in (the oracle's trace time is the host step of the `SampleChannel.Play` call).
//! - at a capture time the frame is composed, drawn and read back as a PNG (the window size, `--size`), and the
//!   drawing code's own record of what it put on screen ([`crate::drawlog`]) is written with it: every picture with
//!   the hit object and skin element it belongs to, its quad in window pixels, tint and blend.
//!
//! Output: `<folder>/<name>.json` and `<folder>/<name>.t<time>.png`. `<name>` is `--fixture-name`, else the map
//! file's name. Settings that lazer's own defaults fix (cursor size 1, hit lighting on, hitsound volume 0.6) are used
//! instead of the user's, as the oracle runs on a fresh lazer storage; the map's own combo colours are off, because the
//! oracle's beatmap has no skin.

use crate::app::BLACK;
use crate::args::Args;
use crate::cursor::Trail;
use crate::drawlog::{self, Body, Drawn, Space};
use crate::frame::compose;
use crate::hud::{HudInfo, PracticeView};
use crate::input::{InputFrame, Judging};
use crate::loader::Loaded;
use crate::offscreen::Replay;
use crate::play::PlayMode;
use crate::playfield::{DrawCtx, Playfield};
use crate::skin::Assets;
use crate::sounds::{make_plan, AudioSettings, SoundEvent, SoundPlan, TimedSound};
use osu_render::{Layout, RenderConfig, Renderer, Scene};
use serde_json::{json, Value};
use std::sync::Arc;

const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];

/// The oracle's game-clock step (`ui-tree --step-ms`, default 4).
pub const STEP_MS: f64 = 4.0;

/// The corners of a picture `size` big centred on `c`, turned by `angle` radians: top-left, top-right, bottom-right,
/// bottom-left (the order of the oracle's `quad`), as eight numbers.
pub fn quad(c: [f32; 2], size: [f32; 2], angle: f32) -> [f32; 8] {
    let (s, k) = angle.sin_cos();
    let (hw, hh) = (size[0] / 2.0, size[1] / 2.0);
    let corner = |x: f32, y: f32| [c[0] + x * k - y * s, c[1] + x * s + y * k];
    let (a, b, d, e) = (corner(-hw, -hh), corner(hw, -hh), corner(hw, hh), corner(-hw, hh));
    [a[0], a[1], b[0], b[1], d[0], d[1], e[0], e[1]]
}

fn drawn_json(d: &Drawn, layout: &Layout) -> Value {
    let (centre, size) = match d.space {
        Space::Playfield => (layout.to_screen(d.centre), [d.size[0] * layout.scale, d.size[1] * layout.scale]),
        Space::Window => (d.centre, d.size),
    };
    let mut v = json!({
        "layer": d.layer,
        "centre": centre,
        "size": size,
        "angle": d.angle,
        "quad": quad(centre, size, d.angle),
        "colour": d.colour,
        "additive": d.additive,
    });
    if let Some((kind, start)) = d.object {
        v["object"] = json!({ "type": kind, "start_time": start });
    }
    if let Some(start) = d.about {
        v["about"] = json!(start);
    }
    if let Some(t) = &d.text {
        v["text"] = json!(t);
        // A text's `size` is its scale factor, not pixels: the font's own size is not known here.
        v["size"] = json!(d.size[0] * if d.space == Space::Playfield { layout.scale } else { 1.0 });
        v.as_object_mut().map(|m| m.remove("quad"));
    }
    v
}

fn body_json(b: &Body, layout: &Layout) -> Value {
    json!({
        "object": { "type": b.object.0, "start_time": b.object.1 },
        "radius": b.radius,
        "radius_px": b.radius * layout.scale,
        "alpha": b.alpha,
        "range": [b.range.0, b.range.1],
        "vertices": b.vertices.iter().flat_map(|p| layout.to_screen(*p)).collect::<Vec<f32>>(),
    })
}

/// One sample of the trace, in the shape of the oracle's `kind: "sample"` entries (`t` is gameplay time).
fn trace_entry(plan: &SoundPlan, step: f64, e: &TimedSound) -> Option<Value> {
    let cue = |c: u32| &plan.cues[c as usize];
    Some(match e.event {
        SoundEvent::Shot { cue: c } => json!({
            "t": step, "event_time": e.time, "kind": "sample", "name": &*cue(c).lookup, "store": "ours",
            "volume": cue(c).volume, "balance": cue(c).balance, "frequency": 1.0, "looping": false, "global_volume": 1.0,
        }),
        SoundEvent::LoopStart { cue: c, volume, balance, ratio, .. } => json!({
            "t": step, "event_time": e.time, "kind": "sample", "name": &*cue(c).lookup, "store": "ours",
            "volume": volume, "balance": balance, "frequency": ratio, "looping": true, "global_volume": 1.0,
        }),
        // Changes and stops of a loop are not `SampleChannel.Play` calls: the oracle's trace has no entry for them.
        SoundEvent::LoopSet { .. } | SoundEvent::LoopStop { .. } => return None,
    })
}

pub fn run(args: &Args, loaded: Loaded) -> Result<(), String> {
    let dir = args.fixture.as_ref().ok_or("--fixture needs a folder")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let name = args.fixture_name.clone().unwrap_or_else(|| args.osu.as_ref().and_then(|p| p.file_stem()).map_or_else(|| "fixture".into(), |s| s.to_string_lossy().into_owned()));
    let (w, h) = args.size;
    let mut r = pollster::block_on(Renderer::new_offscreen(w, h, RenderConfig { background: BLACK, ..Default::default() })).map_err(|e| e.to_string())?;
    crate::say!("adapter: {}", r.adapter_name());
    let assets = Assets::load(&mut r);
    let map_skin_choice = loaded.set_files.as_deref().map(|read| crate::legacy::beatmap::for_play_all(args.skin.as_deref(), &loaded.osu_bytes, &loaded.set_names, read));
    let classic_fallback = map_skin_choice.as_ref().is_some_and(|m| m.classic_fallback);
    let map_skin = map_skin_choice.and_then(|m| m.skin);
    let mut legacy = match crate::legacy::load_with_map(&mut r, args.skin.as_deref(), map_skin.as_ref())? {
        crate::legacy::Selection::Legacy(l) => {
            crate::say!("skin: {} ({} pictures uploaded)", l.name, l.uploaded);
            Some(l)
        }
        crate::legacy::Selection::Argon => None,
    };
    let mut trail = Trail::new();
    if let Some(l) = legacy.as_mut() {
        // OracleBeatmap.GetSkin returns null for a bare file. Pin the fresh oracle's cursor and lighting.
        l.map_colours = false;
        let defaults = crate::settings::Settings { cursor_size: 1.0, auto_cursor_size: false, hit_lighting: true, ..Default::default() };
        l.apply_play_settings(&defaults, loaded.map.difficulty.cs, &mut trail);
    }
    let skin_name = legacy.as_ref().map_or_else(|| "argon".to_string(), |l| l.name.clone());

    let map = Arc::new(loaded.map);
    let settings = AudioSettings::default();
    let plan = Arc::new(make_plan(&map, args.skin.as_deref(), &settings, &loaded.osu_bytes, loaded.set_files.as_deref(), classic_fallback)?);
    let mut replay = match &args.replay {
        Some(p) => crate::offscreen::load_replay(p, &map)?,
        None => crate::autoplay::replay(&map),
    };
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
    crate::replay_source::apply(&mut play, replay.source(), false);
    let mut pf = Playfield::new(Arc::clone(&map));
    if let Some(l) = &legacy {
        pf.recolour(l);
    }
    // Only replay fixtures of the built-in classic skin have the corresponding
    // retained effects and can produce misses. Autoplay needs no second painter.
    let mut effects = (args.replay.is_some() && args.skin.as_deref() == Some("classic") && legacy.is_some())
        .then(|| osu_lazer::playfield::capture::ClassicEffects::new(&map, [w, h]));
    play.set_field_feed(effects.is_some());
    let mut raised = Vec::new();
    // the legacy painter's mods (see `App::attach_legacy_mods`)
    pf.traceable = args.extras.traceable;
    pf.flashlight = args.extras.flashlight.map(crate::legacy_flashlight::LegacyFlashlight::new);

    // A requested time is captured exactly: the oracle's own gameplay clock is not always on its 4 ms grid (the hand-over
    // from the lead-in clock to the track's clock leaves it up to 2 ms off for a while), so a time off the grid gets a
    // host frame of its own and the grid goes on after it.
    let mut want: Vec<f64> = args.fixture_times.clone();
    want.sort_by(f64::total_cmp);
    want.dedup();
    want.last().ok_or("--times names no capture time")?;
    let first_step = (pf.lead_in_ms().min(0.0) / STEP_MS).ceil() * STEP_MS;
    let schedule = schedule(first_step, &want);

    let layout = Layout::for_window(w as f32, h as f32);
    let mut scene = Scene::new();
    let mut input = InputFrame::default();
    let mut keys = crate::legacy::overlay::KeyOverlay::new();
    let mut mod_list = crate::legacy::overlay::ModList::default();
    mod_list.push("AT");
    for c in args.mods.codes() {
        mod_list.push(c);
    }
    let mut sounds: Vec<TimedSound> = Vec::new();
    let mut trace: Vec<Value> = Vec::new();
    let mut snapshots: Vec<Value> = Vec::new();

    let mut next = 0usize;
    for &t in &schedule {
        // lazer: the game loop's update at `t` runs a pass for each replay frame it meets and a last one at `t`, the cursor
        // interpolated between the frames around each pass (`OsuFramedReplayInputHandler`).
        replay.advance(t, |f| {
            input = Replay::input_of(f);
            let counting = pf.keys_counting(f.time, play.score_completed());
            keys.observe_counting(&input, f.time, counting);
            play.frame(f.time, &input);
            if let Some(effects) = &mut effects {
                raised.clear();
                play.take_field_judgements(&mut raised);
                effects.pass(f, play.judge(), &raised);
            }
            trail.push(f.time, input.cursor, keys.cursor.scale(f.time));
        });
        if let (Some(effects), Some(skin)) = (&mut effects, &mut legacy) {
            skin.miss_rolls.extend(effects.finish_frame());
        }
        sounds.clear();
        play.take_sounds(&mut sounds);
        trace.extend(sounds.iter().filter_map(|e| trace_entry(&plan, t, e)));

        let info = HudInfo {
            fail_ms: None,
            time_ms: t,
            rate: args.rate.unwrap_or(args.mods.rate),
            paused: false,
            fps: 0.0,
            frame_ms: 0.0,
            window: [w as f32, h as f32],
            offset_ms: 0.0,
            offset_age_ms: None,
            auto: true,
            debug: false,
            practice: PracticeView { show_ur: true, mouse_buttons: true, ..PracticeView::default() },
            keys,
            mods: mod_list,
            board: None,
        };
        let ctx = DrawCtx { assets: &assets, judge: &play, legacy: legacy.as_deref() };
        // lazer runs every frame: state the painters keep between frames (cursor expand, trail) must see the steps between captures too
        if !(next < want.len() && (t - want[next]).abs() < 1e-9) {
            compose(&mut scene, &mut pf, t, &input, &trail, &info, &ctx, None, None);
            // the renderer is told about each slider's points by the first scene that carries them
            r.render(&scene).map_err(|e| e.to_string())?;
        } else {
            let png = format!("{name}.t{}.png", fmt_time(want[next]));
            drawlog::begin();
            compose(&mut scene, &mut pf, t, &input, &trail, &info, &ctx, None, None);
            let (drawn, bodies) = drawlog::end();
            r.render(&scene).map_err(|e| e.to_string())?;
            let img = r.read_pixels().map_err(|e| e.to_string())?;
            let path = dir.join(&png);
            img.save(&path).map_err(|e| format!("cannot save {}: {e}", path.display()))?;
            // The same scene on white: with the black frame it gives each pixel's coverage, so a comparator can lay our
            // frame over the oracle's background (lazer draws over a picture, we draw over black).
            r.set_clear_color(WHITE);
            r.render(&scene).map_err(|e| e.to_string())?;
            let on_white = r.read_pixels().map_err(|e| e.to_string())?;
            r.set_clear_color(BLACK);
            let white_path = dir.join(png.replace(".png", ".white.png"));
            on_white.save(&white_path).map_err(|e| format!("cannot save {}: {e}", white_path.display()))?;
            snapshots.push(json!({
                "time": t,
                "gameplay_time": t,
                "png": png,
                "objects": drawn.iter().map(|d| drawn_json(d, &layout)).collect::<Vec<_>>(),
                "bodies": bodies.iter().map(|b| body_json(b, &layout)).collect::<Vec<_>>(),
            }));
            crate::say!("{}: t={t} ms, {} pictures, {} slider bodies", path.display(), drawn.len(), bodies.len());
            next += 1;
        }
    }

    let doc = json!({
        "schema": 1,
        "kind": "osu-rs-fixture",
        "map_md5": osu_core::golden::md5_hex(&loaded.osu_bytes),
        "skin": skin_name,
        "size": [w, h],
        "mods": args.mods.codes(),
        "step_ms": STEP_MS,
        "layout": { "scale": layout.scale, "offset": layout.offset },
        "lead_in_start": first_step,
        "snapshots": snapshots,
        "trace": trace,
    });
    let out = dir.join(format!("{name}.json"));
    std::fs::write(&out, serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?).map_err(|e| format!("cannot write {}: {e}", out.display()))?;
    crate::say!("{}: {} snapshots, {} samples", out.display(), want.len(), doc["trace"].as_array().map_or(0, Vec::len));
    Ok(())
}

/// Every host frame of a fixture run: the grid of [`STEP_MS`] steps from `first` up to the last wanted time, and each
/// wanted time that is not on the grid, in order.
fn schedule(first: f64, want: &[f64]) -> Vec<f64> {
    let last = want.last().copied().unwrap_or(first);
    let mut v: Vec<f64> = Vec::with_capacity(((last - first) / STEP_MS) as usize + want.len() + 2);
    let mut k = 0i64;
    loop {
        let t = first + k as f64 * STEP_MS;
        if t > last + 1e-9 {
            break;
        }
        v.push(t);
        k += 1;
    }
    for &w in want {
        if !v.iter().any(|&t| (t - w).abs() < 1e-9) {
            v.push(w);
        }
    }
    v.sort_by(f64::total_cmp);
    v
}

/// A time in a file name: `5644`, or `5644.5`.
fn fmt_time(t: f64) -> String {
    if t.fract() == 0.0 { format!("{}", t as i64) } else { format!("{t}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unturned_quad_lists_top_left_first() {
        let q = quad([10.0, 20.0], [4.0, 2.0], 0.0);
        assert_eq!(q, [8.0, 19.0, 12.0, 19.0, 12.0, 21.0, 8.0, 21.0]);
    }

    #[test]
    fn a_quarter_turn_keeps_the_centre_and_swaps_the_edges() {
        let q = quad([0.0, 0.0], [4.0, 2.0], std::f32::consts::FRAC_PI_2);
        let near = |a: f32, b: f32| (a - b).abs() < 1e-5;
        assert!(near(q[0], 1.0) && near(q[1], -2.0), "{q:?}");
        assert!(near(q[2], 1.0) && near(q[3], 2.0), "{q:?}");
    }

    #[test]
    fn times_are_named_without_a_trailing_zero() {
        assert_eq!(fmt_time(5644.0), "5644");
        assert_eq!(fmt_time(5644.5), "5644.5");
    }
}
