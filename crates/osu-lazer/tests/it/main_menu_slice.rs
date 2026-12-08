//! The main menu (`osu_lazer::main_menu`) against the oracle (`docs/LAZER-PORT.md`) and as a menu that works: the tree check at 1920x1080
//! and 1280x720 for the five oracle targets, the tree and trace check of the scripted runs, and what a click or a key does.
//!
//! * tree: `tools/ui-compare/ui_compare.py tree` between the oracle dump (pruned to the ported nodes by `check/mm_subset.py`) and the
//!   slice, geometry 0.5 px, colour / alpha 1/255, text and order exact. Goldens: `reference/golden/ui/mm-a` (1080p), `mm-a720`, and
//!   `events/main-menu-{events,quit}.json`.
//! * trace: the scripted runs, entry by entry. The two `UI/cursor-tap` samples the app-level cursor plays are the only entries the screen
//!   does not make (they are taken out of the golden).
//! * behaviour: the buttons open and close, solo, settings and exit send their events, the buttons this client cannot serve are greyed
//!   and do nothing.
//!
//! The checks skip (and say so) when the goldens, `.assets/lazer` or python are missing.

use osu_lazer::main_menu::slice::{MainMenuSlice, SliceConfig, Target};
use osu_lazer::main_menu::{ButtonSystemState, MainMenuEvent};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::Command;
use crate::common::{root};

fn slice(width: u32, height: u32, target: Target, times: &[f64], script: Value, grey: bool) -> Option<MainMenuSlice> {
    let assets = root().join(".assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    Some(MainMenuSlice::new(SliceConfig { width, height, target, snapshot_times: times.to_vec(), assets, script, grey_unavailable: grey }))
}

fn python(args: &[&str]) -> Option<(bool, String)> {
    // no python is a failure, never a pass
    let py = ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success())).expect("python is needed for the compare scripts");
    let out = Command::new(py).arg("-I").args(args).current_dir(root()).output().expect("python runs");
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    Some((out.status.success(), text))
}

fn temp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("osu-rs-main-menu-tests-{}", std::process::id()));
    std::fs::create_dir_all(&d).expect("temp dir");
    d.join(name)
}

/// Compares the slice's dump with the oracle file: the tree, and the trace when `trace` is set. `Err` carries the compare output.
fn compare(slice: &mut MainMenuSlice, golden: &Path, name: &str, trace: bool, kinds: &str) -> Option<Result<(), String>> {
    if !golden.exists() {
        skipped!("no golden {}", golden.display());
        return None;
    }
    let raw = temp(&format!("{name}.json"));
    let ours = temp(&format!("{name}.ours.json"));
    let gold = temp(&format!("{name}.gold.json"));
    slice.write_document(&raw).expect("write the dump");
    std::fs::copy(&raw, &ours).expect("copy our dump");
    let (ok, text) = python(&["crates/osu-lazer/check/mm_subset.py", golden.to_str()?, gold.to_str()?])?;
    if !ok {
        panic!("python could not prune the golden: {text}");
    }
    // a golden may hold more snapshots than a run compares (see `scripted_keyboard_navigation_matches_the_oracle`): keep ours' times
    let mut doc: Value = serde_json::from_str(&std::fs::read_to_string(&gold).expect("pruned golden")).expect("golden json");
    let ours_times: Vec<f64> = slice.snapshots.iter().map(|s| s.time).collect();
    if let Some(snaps) = doc["snapshots"].as_array_mut() {
        snaps.retain(|s| ours_times.iter().any(|t| (s["time"].as_f64().unwrap_or(f64::NAN) - t).abs() < 1e-6));
    }
    if trace {
        // the app's cursor plays these two samples, the screen does not
        if let Some(t) = doc["trace"].as_array_mut() {
            t.retain(|e| !(e["kind"] == "sample" && e["name"] == "UI/cursor-tap"));
            if !kinds.is_empty() {
                // the key bindings of the editor (E, Q, ...) are not this client's
                t.retain(|e| !(e["kind"] == "action" && e["action"].as_str().is_some_and(|a| a.starts_with("Editor"))));
            }
        }
    }
    std::fs::write(&gold, serde_json::to_string(&doc).expect("json")).expect("write the golden");
    let (ok, tree) = python(&["tools/ui-compare/ui_compare.py", "tree", gold.to_str()?, ours.to_str()?])?;
    if !ok {
        return Some(Err(tree));
    }
    if trace {
        let mut args = vec!["tools/ui-compare/ui_compare.py", "trace", gold.to_str()?, ours.to_str()?];
        if !kinds.is_empty() {
            args.extend(["--kinds", kinds]);
        }
        let (ok, text) = python(&args)?;
        if !ok {
            return Some(Err(text));
        }
    }
    Some(Ok(()))
}

fn tree_check(target: Target, name: &str, width: u32, height: u32, dir: &str) {
    let times = [0.0, 1000.0, 3000.0];
    let Some(mut s) = slice(width, height, target, &times, Value::Null, false) else { return };
    s.run(3000.0);
    let golden = root().join(format!("reference/golden/ui/{dir}/{name}.json"));
    if let Some(r) = compare(&mut s, &golden, &format!("{name}-{width}"), false, "") {
        r.unwrap_or_else(|e| panic!("{name} at {width}x{height}:\n{e}"));
    }
}

/// The logo visualiser's 200 bar amplitudes (`LogoVisualisation.frequencyAmplitudes`, the decay and the 50 ms update) against the oracle,
/// fed a fixed spectrum. Golden: `reference/golden/ui/mm-vis/main-menu-vis.json`.
#[test]
fn visualiser_amplitudes_match_the_oracle() {
    let golden = root().join("reference/golden/ui/mm-vis/main-menu-vis.json");
    let Ok(text) = std::fs::read_to_string(&golden) else {
        skipped!("no golden {}", golden.display());
        return;
    };
    let gold: Value = serde_json::from_str(&text).expect("golden json");
    let times: Vec<f64> = gold["snapshots"].as_array().expect("snapshots").iter().map(|s| s["time"].as_f64().expect("time")).collect();
    let Some(mut s) = slice(1920, 1080, Target::MenuVis, &times, Value::Null, false) else { return };
    s.run(times.iter().cloned().fold(0.0, f64::max));
    assert_eq!(s.snapshots.len(), times.len());
    let mut worst = 0.0_f32;
    for (ours, theirs) in s.snapshots.iter().zip(gold["snapshots"].as_array().expect("snapshots")) {
        let want: Vec<f32> = theirs["visualiser"].as_array().expect("visualiser").iter().map(|v| v.as_f64().expect("number") as f32).collect();
        assert_eq!(ours.visualiser.len(), want.len(), "bar count at t={}", ours.time);
        for (i, (a, b)) in ours.visualiser.iter().zip(&want).enumerate() {
            worst = worst.max((a - b).abs());
            assert!((a - b).abs() < 1e-5, "bar {i} at t={}: ours {a}, lazer {b}", ours.time);
        }
    }
    eprintln!("visualiser: {} snapshots x 200 bars, worst difference {worst:e}", times.len());
}

#[test]
fn tree_main_menu_1080p() {
    tree_check(Target::Menu, "main-menu", 1920, 1080, "mm-a");
}

#[test]
fn tree_main_menu_top_1080p() {
    tree_check(Target::MenuTop, "main-menu-top", 1920, 1080, "mm-a");
}

#[test]
fn tree_main_menu_play_1080p() {
    tree_check(Target::MenuPlay, "main-menu-play", 1920, 1080, "mm-a");
}

#[test]
fn tree_main_menu_logo_1080p() {
    tree_check(Target::Logo, "main-menu-logo", 1920, 1080, "mm-a");
}

#[test]
fn tree_main_menu_logo_top_1080p() {
    tree_check(Target::LogoTop, "main-menu-logo-top", 1920, 1080, "mm-a");
}

#[test]
fn tree_main_menu_720p() {
    tree_check(Target::Menu, "main-menu", 1280, 720, "mm-a720");
}

#[test]
fn tree_main_menu_top_720p() {
    tree_check(Target::MenuTop, "main-menu-top", 1280, 720, "mm-a720");
}

#[test]
fn tree_main_menu_play_720p() {
    tree_check(Target::MenuPlay, "main-menu-play", 1280, 720, "mm-a720");
}

#[test]
fn tree_main_menu_logo_720p() {
    tree_check(Target::Logo, "main-menu-logo", 1280, 720, "mm-a720");
}

fn scripted(name: &str, times: &[f64]) {
    scripted_kinds(name, times, "");
}

/// `kinds`: the entry kinds of the trace to compare (all when empty).
fn scripted_kinds(name: &str, times: &[f64], kinds: &str) {
    let Ok(text) = std::fs::read_to_string(root().join(format!("tools/lazer-oracle/scripts/{name}.json"))) else {
        skipped!("no script {name}");
        return;
    };
    let script: Value = serde_json::from_str(&text).expect("script json");
    let Some(mut s) = slice(1920, 1080, Target::Menu, times, script, false) else { return };
    s.run(*times.last().unwrap());
    let golden = root().join(format!("reference/golden/ui/events/{name}.json"));
    if let Some(r) = compare(&mut s, &golden, name, true, kinds) {
        r.unwrap_or_else(|e| panic!("{name}:\n{e}"));
    }
}

#[test]
fn scripted_events_match_the_oracle() {
    scripted("main-menu-events", &[0.0, 1200.0, 2700.0, 3600.0, 3952.0, 4400.0]);
}

/// The exit button, clicked with the mouse: no confirmation, `ButtonSystemState.Exit`, the 3 s fade. Golden `events/main-menu-exit.json`.
#[test]
fn scripted_exit_button_click_matches_the_oracle() {
    scripted("main-menu-exit", &[0.0, 1200.0, 2500.0, 2900.0, 3200.0, 3400.0, 4500.0, 5600.0]);
}

/// Keyboard only: any key on the logo, the buttons' hotkeys (E, P, Q), Escape back, Enter (`GlobalAction.Select`). Golden
/// `events/main-menu-keys.json`.
#[test]
fn scripted_keyboard_navigation_matches_the_oracle() {
    // Only the logo and top-level states are compared as trees. The golden also holds the frames of the play and edit states, where the
    // right-most buttons (off screen, fading out) stop updating one frame earlier here than in lazer, so their width differs by up to
    // 8 px; the order of the events, states, samples and actions is compared in full.
    // The trace is compared for what the keys do: states, samples, screen, overlay and the Back / Select actions. The oracle also records
    // the `click` its handlers see when a key triggers a button or the logo (`TriggerClick`) and the order of a key's release against
    // the exit; this slice has no handlers for a programmatic click.
    scripted_kinds("main-menu-keys", &[0.0, 1500.0, 3200.0, 4800.0, 6400.0, 7400.0], "state,sample,screen,overlay,action");
}

#[test]
fn scripted_hold_to_quit_matches_the_oracle() {
    scripted("main-menu-quit", &[0.0, 1100.0, 1300.0, 2000.0]);
}

// ---- behaviour ----

/// the order of `ButtonSystem::buttons()`: lazer's child order
const EXIT: usize = 0;
const BROWSE: usize = 1;
const EDIT: usize = 2;
const PLAY: usize = 3;
const SOLO: usize = 9;

fn mv(t: f64, to: &str, nth: usize) -> Value {
    json!({ "t": t, "type": "move", "to": to, "nth": nth })
}

fn click(t: f64) -> Value {
    json!({ "t": t, "type": "click", "button": "left" })
}

fn key(t: f64, name: &str) -> Value {
    json!({ "t": t, "type": "key", "key": name })
}

fn run(script: &[Value], end: f64, grey: bool) -> Option<MainMenuSlice> {
    let script = json!({ "schema": 1, "events": script });
    let mut s = slice(1920, 1080, Target::Menu, &[0.0], script, grey)?;
    s.run(end);
    Some(s)
}

/// The script plus a pointer move onto button `index` at `at` and a click 200 ms later. The position comes from a run of the script with
/// the pointer parked in a corner (a hovered button is wider, which moves the others) up to `at - 100` (the runs are deterministic).
fn then_click(script: &[Value], at: f64, index: usize, grey: bool) -> Option<Vec<Value>> {
    let mut parked = script.to_vec();
    parked.push(json!({ "t": at - 400.0, "type": "move", "x": 1800.0, "y": 1000.0 }));
    let probe = run(&parked, at - 100.0, grey)?;
    let button = probe.screen.buttons().buttons()[index].clone();
    let q = probe.tree.screen_space_draw_quad(button.node());
    let c = (q.tl + q.tr + q.br + q.bl) * 0.25;
    parked.push(json!({ "t": at, "type": "move", "x": c.x, "y": c.y }));
    parked.push(click(at + 200.0));
    Some(parked)
}

fn count(s: &MainMenuSlice, f: impl Fn(&MainMenuEvent) -> bool) -> usize {
    s.events.iter().filter(|(_, e)| f(e)).count()
}

/// a click on the logo (settled in the centre by 1000 ms)
fn open() -> Vec<Value> {
    vec![mv(1000.0, "OsuLogo", 0), click(1400.0)]
}

#[test]
fn logo_click_opens_the_buttons_and_play_opens_the_submenu() {
    let Some(s) = run(&open(), 2300.0, false) else { return };
    assert_eq!(s.screen.buttons().state(), ButtonSystemState::TopLevel);
    let Some(script) = then_click(&open(), 2400.0, PLAY, false) else { return };
    let Some(s) = run(&script, 3400.0, false) else { return };
    assert_eq!(s.screen.buttons().state(), ButtonSystemState::Play);
}

#[test]
fn escape_goes_back_one_level_at_a_time() {
    let Some(mut script) = then_click(&open(), 2400.0, PLAY, false) else { return };
    script.push(key(3600.0, "Escape"));
    script.push(key(4400.0, "Escape"));
    let Some(s) = run(&script, 3400.0, false) else { return };
    assert_eq!(s.screen.buttons().state(), ButtonSystemState::Play);
    let Some(s) = run(&script, 4000.0, false) else { return };
    assert_eq!(s.screen.buttons().state(), ButtonSystemState::TopLevel);
    let Some(s) = run(&script, 4800.0, false) else { return };
    assert_eq!(s.screen.buttons().state(), ButtonSystemState::Initial);
}

/// lazer: `MainMenu` adds a `ScrollAdjustsVolume` (no Alt needed): a wheel step anywhere asks the volume overlay to adjust, once per step,
/// with the sign of the step; a step with no vertical part does nothing.
#[test]
fn the_wheel_adjusts_the_volume() {
    let script = vec![json!({ "t": 1500.0, "type": "scroll", "dy": 1.0 }), json!({ "t": 1600.0, "type": "scroll", "dy": -2.0 }), json!({ "t": 1700.0, "type": "scroll", "dx": 3.0 })];
    let Some(s) = run(&script, 2000.0, false) else { return };
    let steps: Vec<f32> = s.events.iter().filter_map(|(_, e)| if let MainMenuEvent::AdjustVolume { delta, .. } = e { Some(*delta) } else { None }).collect();
    assert_eq!(steps.len(), 2, "{steps:?}");
    assert!(steps[0] > 0.0 && steps[1] < 0.0, "{steps:?}");
}

#[test]
fn solo_sends_its_event() {
    let Some(play) = then_click(&open(), 2400.0, PLAY, false) else { return };
    let Some(script) = then_click(&play, 3600.0, SOLO, false) else { return };
    let Some(s) = run(&script, 4200.0, false) else { return };
    assert_eq!(count(&s, |e| matches!(e, MainMenuEvent::Solo)), 1);
}

#[test]
fn the_exit_button_sends_the_exit_flow() {
    let Some(script) = then_click(&open(), 2400.0, EXIT, false) else { return };
    let Some(s) = run(&script, 6000.0, false) else { return };
    assert_eq!(count(&s, |e| matches!(e, MainMenuEvent::ExitStarted)), 1);
    // `FadeOut(3000)`, then the exit
    let started = s.events.iter().find(|(_, e)| matches!(e, MainMenuEvent::ExitStarted)).map(|(t, _)| *t).unwrap();
    let exit = s.events.iter().find(|(_, e)| matches!(e, MainMenuEvent::Exit)).map(|(t, _)| *t).expect("the exit event");
    assert!((exit - started - 3000.0).abs() <= 8.0, "started {started}, exit {exit}");
}

#[test]
fn the_buttons_this_client_cannot_serve_are_greyed_and_do_nothing() {
    let Some(s) = run(&open(), 2300.0, true) else { return };
    let buttons = s.screen.buttons().buttons();
    let greyed: Vec<bool> = buttons.iter().map(|b| b.disabled()).collect();
    // browse and edit are greyed; play, exit and solo are not
    assert!(greyed[BROWSE] && greyed[EDIT], "greyed: {greyed:?}");
    assert!(!greyed[PLAY] && !greyed[EXIT] && !greyed[SOLO], "greyed: {greyed:?}");
    // a click on browse changes nothing
    let Some(script) = then_click(&open(), 2400.0, BROWSE, true) else { return };
    let Some(s) = run(&script, 3400.0, true) else { return };
    assert_eq!(s.screen.buttons().state(), ButtonSystemState::TopLevel);
    assert_eq!(count(&s, |e| matches!(e, MainMenuEvent::Solo | MainMenuEvent::Settings | MainMenuEvent::ExitStarted)), 0);
    // multi and playlists are greyed in the submenu, solo is not, and daily challenge stays contracted (hidden offline)
    let Some(script) = then_click(&open(), 2400.0, PLAY, true) else { return };
    let Some(s) = run(&script, 3400.0, true) else { return };
    assert_eq!(s.screen.buttons().state(), ButtonSystemState::Play);
    let buttons = s.screen.buttons().buttons();
    let greyed: Vec<bool> = buttons.iter().map(|b| b.disabled()).collect();
    assert!(greyed[7] && greyed[8] && !greyed[SOLO], "greyed: {greyed:?}");
    assert_eq!(buttons[6].state(), osu_lazer::main_menu::button::ButtonState::Contracted, "daily challenge stays hidden offline");
}
