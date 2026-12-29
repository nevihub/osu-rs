//! A synthetic chart and device batches shared with tools/differential/live_input.py.
//! No recording, real device or audio output is required. Replay playback never enters this test.
use super::*;
use serde::Deserialize;

const MAP: &[u8] = include_bytes!("../../../../tools/differential/live.osu");
const REPORTS: &str = include_str!("../../../../tools/differential/live-reports.json");

#[derive(Deserialize, PartialEq, Debug)]
struct Report {
    time: f64,
    kind: String,
    #[serde(default)]
    x: f32,
    #[serde(default)]
    y: f32,
}

impl Report {
    fn event(&self) -> TimedInput {
        let kind = if self.kind == "move" {
            InputKind::Move { cursor: [self.x, self.y] }
        } else {
            let (button, state) = self.kind.split_once('_').unwrap();
            let button = match button {
                "Z" => Button::Z, "X" => Button::X,
                "MouseLeft" => Button::MouseLeft, "MouseRight" => Button::MouseRight,
                _ => panic!("unknown button {button}"),
            };
            assert!(matches!(state, "up" | "down"));
            InputKind::Button { button, down: state == "down" }
        };
        TimedInput { time_ms: self.time, kind, stamp_qpc: 0 }
    }
}

#[derive(Deserialize)]
struct ResultRow {
    index: usize,
    nested: Option<String>,
    grade: String,
    clock: f64,
    offset: f64,
}

#[derive(Deserialize)]
struct Step {
    time: f64,
    sent: usize,
    x: f32,
    y: f32,
    buttons: u8,
    tracked: Vec<usize>,
    results: Vec<ResultRow>,
}

#[derive(Deserialize)]
struct Script {
    step: f64,
    end: f64,
    reports: Vec<Report>,
}

#[derive(Deserialize)]
struct Play {
    schema: u32,
    lazer_version: String,
    map_md5: String,
    script: Script,
    mods: String,
    steps: Vec<Step>,
}

fn setup(hz: u32, strict: bool) -> (App, Box<dyn std::any::Any>) {
    crate::fps_view::set_monitor_hz(if hz == 1000 { 280.0 } else { hz as f64 / 4.0 });
    crate::settings::update_live(|s| s.frame_limit = crate::settings::FrameLimit::Limit2x);
    let mut mods = Mods::none();
    mods.assist.strict_tracking = strict;
    let (mut app, device) = super::resume_tests::test_app_with_mods(MAP, mods);
    app.entry.practice.holding = false;
    app.args.lazer_input_timing = true;
    app.feed.mouse_buttons = true;
    (app, device)
}

fn check_live_capture(data: &[u8], name: &str, hz: u32, mods: &str, reports: &[Report]) -> usize {
    let Play { schema, lazer_version, map_md5, script, steps, mods: actual } = serde_json::from_slice(data).unwrap();
    assert_eq!(schema, 1);
    assert_eq!(lazer_version, osu_core::golden::LAZER_VERSION);
    assert_eq!(map_md5, osu_core::golden::md5_hex(MAP));
    assert_eq!(actual, mods);
    assert_eq!(script.reports, reports);
    assert_eq!(script.end, 4240.0);
    assert!((script.step - 1000.0 / hz as f64).abs() < 1e-10);
    assert!(steps[0].time < reports[0].time && steps[0].sent == 0);
    assert!(steps.last().unwrap().time >= script.end);
    let (mut app, _device) = setup(hz, mods == "ST");
    app.input.seed_pointer([steps[0].x, steps[0].y]);
    let events: Vec<_> = reports.iter().map(Report::event).collect();
    let mut sent = 0;
    let mut judged = 0;
    for (i, step) in steps.iter().enumerate() {
        let at = step.time;
        let context = || format!("{name} pass {i} at {at} ms");
        let prev = app.feed.feeder.fed_to();
        if i != 0 {
            assert!((at - prev - script.step).abs() < 0.001, "{}", context());
            assert!((app.live_step().unwrap() - script.step).abs() < 1e-10);
            let end = events.partition_point(|e| e.time_ms <= prev + script.step);
            assert_eq!(step.sent, end, "{}", context());
        }
        // lazer: InputManager.Update dispatches before FrameStabilityContainer.UpdateSubTree.
        // Give both sides the same actual update times, including the interpolator's residual drift.
        app.feed_events(&events[sent..step.sent]);
        sent = step.sent;
        app.flush_frame_mouse();
        let immediate = app.judge.played_judgements().len();
        app.feed.feeder.frame(app.judge.as_mut(), &app.input, at);
        let j = app.judge.field_judge().unwrap();
        let p = j.cursor();
        // lazer round-trips through the screen transform. Its inverse is only accurate to f32.
        assert!((p.x - step.x).abs() < 0.001 && (p.y - step.y).abs() < 0.001, "{} cursor {p:?} vs {},{}", context(), step.x, step.y);
        let [l, r] = j.pressed_buttons();
        assert_eq!(u8::from(l) | (u8::from(r) << 1), step.buttons, "{} buttons", context());
        let tracking: Vec<_> = (0..j.map().objects.len()).filter(|&k| j.slider_tracking(k) == Some(true)).collect();
        assert_eq!(tracking, step.tracked, "{} tracking", context());
        let played = app.judge.played_judgements();
        assert_eq!(played.len() - judged, step.results.len(), "{} results", context());
        for expected in &step.results {
            let result = &played[judged];
            let clock = if judged < immediate { prev } else { at };
            assert_eq!((result.index, result.nested.map(|n| n.name()), result.result.name()),
                       (expected.index, expected.nested.as_deref(), expected.grade.as_str()), "{}", context());
            assert!((clock - expected.clock).abs() < 1e-8, "{} judgement clock {clock} vs {}", context(), expected.clock);
            assert!((result.time_offset - expected.offset).abs() < 1e-8, "{} offset {} vs {}", context(), result.time_offset, expected.offset);
            judged += 1;
        }
    }
    assert_eq!((sent, judged), (events.len(), 9));
    steps.len()
}

#[test]
fn scripted_device_batches_match_lazer() {
    let _pure = crate::edition::TestPure::start();
    let reports: Vec<Report> = serde_json::from_str(REPORTS).unwrap();
    let captures = std::env::var_os("OSU_DIFF_LIVE").map(std::path::PathBuf::from);
    let mut checked = 0;
    let mut updates = 0;
    for hz in [240, 576, 1000] {
        for mods in ["NM", "ST"] {
            let name = format!("{hz}-{mods}");
            let private;
            let data = if let Some(dir) = &captures {
                let path = dir.join(format!("{name}.json"));
                private = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
                &private
            } else {
                crate::reference_file(&format!("golden/live-input/{name}.json"))
            };
            updates += check_live_capture(data, &name, hz, mods, &reports);
            checked += 1;
        }
    }
    assert_eq!(checked, 6);
    println!("{checked} headless live cases matched across {updates} updates");
}

/// The event-time control for the same script. The first two taps immediately
/// follow moves off and onto their circles. The third isolates the OD5 boundary.
#[test]
fn event_clock_control_uses_report_time_and_aim() {
    let _pure = crate::edition::TestPure::start();
    let reports: Vec<Report> = serde_json::from_str(REPORTS).unwrap();
    let events: Vec<_> = reports.iter().map(Report::event).collect();
    for batch in [1, events.len()] {
        let (mut app, _device) = setup(1000, false);
        app.args.lazer_input_timing = false;
        app.feed.feeder.frame(app.judge.as_mut(), &app.input, 0.0);
        for chunk in events.chunks(batch) {
            app.feed_events(chunk);
        }
        app.feed.feeder.frame(app.judge.as_mut(), &app.input, 4240.0);
        let played = app.judge.played_judgements();
        let circle = |i| played.iter().find(|j| j.index == i).unwrap();
        assert_eq!(circle(1).result.name(), "Miss");
        // X already hit this circle. In the update-clock case the later mouse click gets it.
        assert_eq!((circle(2).result.name(), circle(2).time_offset), ("Great", 0.625));
        assert_eq!((circle(3).result.name(), circle(3).time_offset), ("Ok", 50.125));
    }
}

/// Runs even on a clean checkout with no private captures.
#[test]
fn scripted_device_batches_after_a_draw_stall() {
    let _pure = crate::edition::TestPure::start();
    let reports: Vec<Report> = serde_json::from_str(REPORTS).unwrap();
    let events: Vec<_> = reports.iter().map(Report::event).collect();
    for hz in [240, 576, 1000] {
        for mods in ["NM", "ST"] {
            let name = format!("{hz}-{mods}");
            let (mut app, _device) = setup(hz, mods == "ST");
            app.feed.feeder.frame(app.judge.as_mut(), &app.input, 0.0);
            let step = app.live_step().unwrap();
            assert_eq!(step, 1000.0 / hz as f64);
            app.feed_events(&events);
            app.advance_live(4240.0, step, true);
            let grades: Vec<_> = app.judge.played_judgements().iter().map(|j| j.result.name()).collect();
            assert_eq!(grades, ["Great", "SliderTailHit", "IgnoreHit", "Great", "Great",
                                if hz == 576 { "Great" } else { "Ok" }, "Great",
                                if mods == "ST" { "LargeTickMiss" } else { "SliderTailHit" }, "IgnoreHit"], "{name}");
        }
    }
}

/// One circle at 10 s: the opening break keeps a focus-loss pause deferred, so live updates stay on.
const INACTIVE_UPDATE_MAP: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[HitObjects]\n256,192,10000,1,0\n";

/// Three circles on one path at 1 s, 1.5 s and 2 s for a delayed batch across hitches.
const DELAYED_BATCH_MAP: &[u8] = b"osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,2,0,100,1,0\n\n[HitObjects]\n100,100,1000,1,0\n256,192,1500,1,0\n400,300,2000,1,0\n";

/// lazer: GameHost.cs IsActive.BindTo(Window.IsActive), RegisterThread binds each thread's IsActive, and
/// GameThread.updateMaximumHz sets Clock.MaximumUpdateHz to InactiveHz (DEFAULT_INACTIVE_HZ = 60) while inactive,
/// whatever the frame sync mode selected.
#[test]
fn inactive_window_uses_the_framework_inactive_update_rate() {
    let _pure = crate::edition::TestPure::start();
    let saved = crate::settings::current();
    let monitor = crate::fps_view::monitor_hz();
    crate::settings::update_live(|s| s.frame_limit = crate::settings::FrameLimit::Limit2x);
    crate::fps_view::set_monitor_hz(60.0);
    let (mut app, _device) = super::resume_tests::test_app_with_map(INACTIVE_UPDATE_MAP);
    app.args.lazer_input_timing = true;
    app.entry.practice.holding = false;
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 0.0);
    assert!(app.in_break());
    assert_eq!(app.live_step(), Some(1000.0 / 240.0), "active window: 4 x 60 Hz update target");
    app.window_event(WindowEvent::Focused(false));
    assert!(app.pause.flow.focus_pending() && !app.pause.flow.paused());
    assert_eq!(app.live_step(), Some(1000.0 / 60.0), "inactive window: the framework inactive update rate");
    app.window_event(WindowEvent::Focused(true));
    assert_eq!(app.live_step(), Some(1000.0 / 240.0), "active again after focus returns");
    crate::fps_view::set_monitor_hz(monitor);
    crate::settings::update_live(|s| *s = saved);
}

/// lazer: InputManager.Update collects keyboard reports before pointer reports and applies each in order at the
/// previous completed gameplay time; a report on an update boundary belongs to the update before it.
/// One delayed batch spans long hitches: coalesced ticks must not move presses, releases or aim, and two keys
/// pressed at the same timestamp both count in that update (OsuInputManager LeftButton and RightButton).
#[test]
fn delayed_press_release_batch_stays_on_its_update_clock_and_keeps_simultaneous_keys_ordered() {
    let _pure = crate::edition::TestPure::start();
    let saved = crate::settings::current();
    let monitor = crate::fps_view::monitor_hz();
    crate::settings::update_live(|s| s.frame_limit = crate::settings::FrameLimit::Unlimited);
    crate::fps_view::set_monitor_hz(60.0);
    let (mut app, _device) = super::resume_tests::test_app_with_mods(DELAYED_BATCH_MAP, Mods::none());
    app.args.lazer_input_timing = true;
    app.entry.practice.holding = false;
    app.input.seed_pointer([100.0, 100.0]);
    app.feed.feeder.frame(app.judge.as_mut(), &app.input, 0.0);
    assert_eq!(app.live_step(), Some(1.0));
    app.stats.trace = Some(super::input_trace::InputTrace::new(&app.audio, 0.0));
    let ev = |time_ms, button, down| TimedInput { time_ms, kind: InputKind::Button { button, down }, stamp_qpc: 0 };
    let mv = |time_ms, cursor| TimedInput { time_ms, kind: InputKind::Move { cursor }, stamp_qpc: 0 };
    let events = [
        ev(1000.0, Button::Z, true),
        ev(1000.5, Button::Z, false),
        mv(1490.5, [256.0, 192.0]),
        ev(1499.5, Button::X, true),
        ev(1500.5, Button::X, false),
        mv(1990.5, [400.0, 300.0]),
        ev(1999.5, Button::Z, true),
        ev(1999.5, Button::X, true),
        ev(2000.5, Button::Z, false),
        ev(2000.5, Button::X, false),
    ];
    app.feed_events(&events);
    app.flush_frame_mouse();
    let trace = app.stats.trace.as_ref().unwrap().export(&app.audio, app.feed.qpc);
    assert_eq!(trace["live_updates"], 215);
    assert_eq!(trace["coalesced_ticks"], 1785);
    for (index, time_ms) in [(0, 999.0), (1, 1499.0), (2, 1999.0)] {
        let result = app.judge.result(index).unwrap_or_else(|| panic!("circle {index} has no result"));
        assert_eq!(result.kind, crate::skin::Judgement::Great, "circle {index}: {result:?}");
        assert!((result.time_ms - time_ms).abs() < 1e-9, "circle {index} hit at {} instead of {time_ms}", result.time_ms);
    }
    assert_eq!(app.judge.played_judgements().len(), 3, "the simultaneous second key adds no result on the judged circle");
    assert!(app.judge.recorded_frames().unwrap().iter().any(|f| f.time == 1999.0 && f.left && f.right), "simultaneous keys land in one update frame");
    assert!(!app.input.z && !app.input.x && !app.input.mouse_left && !app.input.mouse_right);
    crate::fps_view::set_monitor_hz(monitor);
    crate::settings::update_live(|s| *s = saved);
}
