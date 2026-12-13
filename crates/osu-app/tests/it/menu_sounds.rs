//! The lazer main menu through the app's `LazerMenu` (no window, no sound device): every sample plays exactly once, the goodbye follows
//! `MenuVoice`, and a second exit request with the dialog open presses its Ok button. Skips (and says so) without `.assets/lazer`.

use crate::common::root;
use osu_app::lazer_menu::{LazerMenu, MenuAction};
use osu_lazer::main_menu::beat::BeatSource;
use osu_ui::MouseButton;

fn menu() -> Option<LazerMenu> {
    let assets = root().join(".assets/lazer");
    let fonts = osu_lazer::main_menu::events::try_load_fonts(&assets).ok()?;
    let mut m = LazerMenu::new(fonts, &assets, [1280.0, 720.0]);
    m.skip_intro();
    m.set_manual_clock(0.0);
    Some(m)
}

struct Run {
    menu: LazerMenu,
    t: f64,
    samples: Vec<(f64, String)>,
    actions: Vec<(f64, &'static str)>,
}

impl Run {
    fn frame(&mut self) {
        self.t += 16.0;
        self.menu.set_manual_clock(self.t);
        for a in self.menu.frame(&BeatSource::default()) {
            match a {
                MenuAction::Sound(s) => self.samples.push((self.t, s.name)),
                MenuAction::ExitStarted => self.actions.push((self.t, "exit-started")),
                MenuAction::Exit => self.actions.push((self.t, "exit")),
                _ => {}
            }
        }
    }

    fn run_for(&mut self, ms: f64) {
        let end = self.t + ms;
        while self.t < end {
            self.frame();
        }
    }

    fn count(&self, name: &str) -> usize {
        self.samples.iter().filter(|s| s.1 == name).count()
    }
}

fn run() -> Option<Run> {
    let mut r = Run { menu: menu()?, t: 0.0, samples: Vec::new(), actions: Vec::new() };
    r.run_for(1500.0);
    r.samples.clear();
    Some(r)
}

/// lazer: the logo click plays `osu-logo-select` once; hovering a menu button plays its hover sample once; pressing it plays its select once.
/// (A second copy of each, from the screen's own event list and from the handler report, used to play every one twice.)
#[test]
fn a_logo_click_a_hover_and_a_button_click_each_play_their_sample_once() {
    let Some(mut r) = run() else {
        skipped!(".assets/lazer has no fonts");
        return;
    };
    // the logo sits in the middle of the screen
    r.menu.mouse_move(640.0, 360.0);
    r.run_for(100.0);
    r.menu.mouse_button(MouseButton::Left, true);
    r.frame();
    r.menu.mouse_button(MouseButton::Left, false);
    r.run_for(1500.0);
    assert_eq!(r.count("Menu/osu-logo-select"), 1, "{:?}", r.samples);
    // every sample of the click is one entry: none is repeated in the same frame
    let mut seen = std::collections::HashSet::new();
    for s in &r.samples {
        assert!(seen.insert((s.0.to_bits(), s.1.clone())), "{} played twice in one frame at {}: {:?}", s.1, s.0, r.samples);
    }
    // the button row is open: move over the first button (the play button, left of the logo) and click it
    r.samples.clear();
    r.menu.mouse_move(200.0, 360.0);
    r.run_for(200.0);
    let hovers = r.count("Menu/button-hover");
    assert_eq!(hovers, 1, "one hover sample per hover: {:?}", r.samples);
    r.menu.mouse_button(MouseButton::Left, true);
    r.frame();
    r.menu.mouse_button(MouseButton::Left, false);
    r.run_for(50.0);
    assert_eq!(r.count("UI/button-select"), 1, "one select sample per click: {:?}", r.samples);
    assert_eq!(r.count("Menu/button-hover"), 1, "{:?}", r.samples);
}

/// lazer: IntroScreen.OnResuming: the goodbye fades the game over 3000 ms with `MenuVoice` on and over 500 ms with it off.
#[test]
fn the_goodbye_without_the_menu_voice_ends_after_500_ms() {
    let Some(mut r) = run() else {
        skipped!(".assets/lazer has no fonts");
        return;
    };
    osu_app::settings::update_live(|s| s.menu_voice = false);
    // a full hold of Escape exits without the dialog (`exitConfirmedViaHoldOrClick`)
    r.menu.key(osu_ui::Key::ESCAPE, true);
    r.run_for(4500.0);
    let started = r.actions.iter().find(|a| a.1 == "exit-started").map(|a| a.0).expect("the goodbye started");
    let exit = r.actions.iter().find(|a| a.1 == "exit").map(|a| a.0).expect("the game exits");
    assert!((exit - started - 500.0).abs() < 40.0, "exit {} ms after the goodbye started", exit - started);
    assert!(r.menu.exit_black() > 0.98 * 0.99 - 0.01, "the game is dimmed to 1 %");
    assert_eq!(r.count("Intro/seeya") + r.count("Intro/Welcome/seeya"), 0, "no goodbye voice");
}

/// lazer: MainMenu.OnExiting: a second exit request while `ConfirmExitDialog` is open presses its Ok button (the dialog has one), so the exit
/// goes ahead; the first request only opens the dialog.
#[test]
fn a_second_exit_request_with_the_dialog_open_confirms_it() {
    let Some(mut r) = run() else {
        skipped!(".assets/lazer has no fonts");
        return;
    };
    r.menu.request_exit();
    r.run_for(1500.0);
    assert!(r.actions.is_empty(), "the first request only opens the dialog: {:?}", r.actions);
    r.menu.request_exit();
    r.run_for(1500.0);
    assert!(r.actions.iter().any(|a| a.1 == "exit-started"), "the second request pressed Ok: {:?}", r.actions);
}

/// The real loaders read MenuVoice at startup. The goodbye reads the same bindable again on exit.
#[test]
fn a_live_voice_change_matches_the_intro_samples_and_goodbye_fade() {
    use osu_app::{lazer_menu::{intro_welcome_samples, outro_volume}, settings};
    let path = root().join("reference/golden/overlays/menu-voice.json");
    let Ok(data) = std::fs::read(&path) else {
        skipped!("no golden {}", path.display());
        return;
    };
    let golden: serde_json::Value = serde_json::from_slice(&data).expect("menu-voice oracle");
    let rows = golden["snapshots"].as_array().unwrap();
    assert_eq!(rows.len(), 12);
    let saved = (settings::intro_sequence(), settings::menu_voice());
    let mut covered = std::collections::HashSet::new();
    for row in rows {
        let (input, probe) = (&row["input"], &row["probe"]);
        let intro = match input["kind"].as_str().unwrap() {
            "IntroCircles" => 0,
            "IntroWelcome" => 1,
            "IntroTriangles" => 2,
            other => panic!("unexpected intro {other}"),
        };
        let start = input["start"].as_bool().unwrap();
        let exit = input["exit"].as_bool().unwrap();
        assert!(covered.insert((intro, start, exit)));
        settings::update_live(|s| { s.intro_sequence = intro; s.menu_voice = start; });
        let Some(mut r) = run() else {
            settings::update_live(|s| (s.intro_sequence, s.menu_voice) = saved);
            skipped!(".assets/lazer has no fonts");
            return;
        };
        let expected: Vec<_> = ["welcome", "piano"].iter().filter_map(|key| probe[key].as_str()).collect();
        let kind = r.menu.intro_kind();
        assert_eq!(intro_welcome_samples(kind, false, settings::menu_voice()), expected, "intro {input}");
        settings::update_live(|s| s.menu_voice = exit);
        r.menu.key(osu_ui::Key::ESCAPE, true);
        r.run_for(4500.0);
        let played: Vec<_> = r.samples.iter().filter(|(_, name)| name.starts_with("Intro/")).collect();
        assert_eq!(played.len() as u64, probe["plays"].as_u64().unwrap(), "{input}");
        for (_, sample) in played {
            assert_eq!(sample, probe["goodbye"].as_str().unwrap(), "{input}");
        }
        let time = |event| r.actions.iter().find(|a| a.1 == event).map(|a| a.0).expect("exit event");
        let fade = probe["fade_ms"].as_f64().unwrap();
        assert!((time("exit") - time("exit-started") - fade).abs() <= 16.0, "{input} {:?}", r.actions);
        let at = time("exit-started");
        r.menu.set_manual_clock(at + fade * 0.5);
        assert!((r.menu.exit_black() - 0.495).abs() < 1e-6, "{input}");
        let volumes = probe["volumes"].as_array().unwrap();
        assert_eq!(volumes.len(), 13);
        for point in volumes {
            let value = outro_volume(settings::menu_voice(), point["ms"].as_f64().unwrap());
            assert!((value - point["value"].as_f64().unwrap()).abs() < 1e-12, "{input} {point} got {value}");
        }
    }
    settings::update_live(|s| (s.intro_sequence, s.menu_voice) = saved);
}
