use osu_app::game::{display_changed, fullscreen_on, ime_view_origin, pick_exclusive};
use osu_app::settings::{DisplayMode, Settings};
use winit::window::Fullscreen;

mod display_tests {
    use super::*;

    /// The framework's WindowMode -> WindowState mapping (`SDL3Window.setupWindowing` handler) from
    /// `reference/golden/display-settings/display-settings.json`, as winit requests: Windowed is no
    /// fullscreen request (the maximised-restore case is the OS/winit's own window state), Borderless
    /// is borderless, and Fullscreen with no monitor to take an exclusive mode from falls back to
    /// borderless (with modes offered, the exclusive pick is the golden-compared `pick_exclusive`).
    #[test]
    fn window_mode_mapping_matches_the_framework_golden() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/golden/display-settings/display-settings.json");
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        let g: serde_json::Value = serde_json::from_str(&text).expect("display-settings golden");
        for row in g["window_modes"]["rows"].as_array().unwrap() {
            if row["step"].as_str().unwrap() != "pick" {
                continue;
            }
            let (mode, want) = match row["picked"].as_str().unwrap() {
                "Windowed" => (DisplayMode::Windowed, "none"),
                "Borderless" => (DisplayMode::Borderless, "borderless"),
                "Fullscreen" => (DisplayMode::Fullscreen, "borderless"),
                other => panic!("picked {other}"),
            };
            let got = match fullscreen_on(mode, None) {
                None => "none",
                Some(Fullscreen::Borderless(_)) => "borderless",
                Some(Fullscreen::Exclusive(_)) => "exclusive",
            };
            assert_eq!(got, want, "pick {} (maximised {})", row["picked"], row["maximised_before"]);
        }
        // An unsupported configured mode takes the framework default (Windowed on desktop); ours
        // only ever stores the three valid modes, so there is no invalid state to map.
        let bad = g["window_modes"]["rows"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["step"].as_str().unwrap() == "setup_unsupported_99")
            .unwrap();
        assert_eq!(bad["window_mode_after_setup"].as_str().unwrap(), g["window_modes"]["default_desktop"].as_str().unwrap());
    }

    #[test]
    fn modes_map_to_winit_requests() {
        assert!(fullscreen_on(DisplayMode::Windowed, None).is_none());
        assert!(matches!(fullscreen_on(DisplayMode::Borderless, None), Some(Fullscreen::Borderless(None))));
        // no monitor to take an exclusive mode from: borderless, never a silent window
        assert!(matches!(fullscreen_on(DisplayMode::Fullscreen, None), Some(Fullscreen::Borderless(None))));
    }

    #[test]
    fn only_a_changed_screen_mode_switches_the_window() {
        let a = Settings::default();
        let mut b = a.clone();
        assert!(!display_changed(&a, &b));
        b.display = DisplayMode::Windowed;
        assert!(display_changed(&a, &b));
        b.display = a.display;
        b.master = 0.3;
        assert!(!display_changed(&a, &b));
        // the picked fullscreen resolution switches the display mode too; the windowed size resizes instead
        b.fullscreen_size = [1920, 1080];
        assert!(display_changed(&a, &b));
        b.fullscreen_size = a.fullscreen_size;
        b.windowed_size = [800, 600];
        assert!(!display_changed(&a, &b));
    }

    #[test]
    fn the_picked_fullscreen_size_picks_sdl_closest_mode() {
        // (size, refresh millihertz, bit depth); expectations derived from SDL's
        // SDL_GetClosestFullscreenDisplayMode / cmpmodes (see pick_exclusive).
        let modes: Vec<([u32; 2], u32, u16)> = vec![
            ([1920, 1080], 60_000, 32),
            ([1920, 1080], 165_000, 32),
            ([2560, 1440], 144_000, 32),
            ([1280, 720], 240_000, 32),
        ];
        let bounds = [2560, 1440];
        // At the picked size the refresh closest to the current (requested) rate wins, not the fastest.
        assert_eq!(pick_exclusive(&modes, [1920, 1080], bounds, 60_000, 60_000), Some(0), "1920x1080 at the requested 60 Hz");
        assert_eq!(pick_exclusive(&modes, [1920, 1080], bounds, 165_000, 60_000), Some(1), "1920x1080 at the requested 165 Hz");
        // Default targets the native bounds size.
        assert_eq!(pick_exclusive(&modes, [9999, 9999], bounds, 60_000, 60_000), Some(2), "Default: the native bounds size");
        // An unoffered size still picks the closest mode (here the equal-aspect smaller mode wins the scan).
        assert_eq!(pick_exclusive(&modes, [800, 600], bounds, 60_000, 60_000), Some(3), "800x600 unoffered: closest is 1280x720");
        // Wider than every mode: the bounds fallback supplies the pick.
        assert_eq!(pick_exclusive(&modes, [3000, 2000], [1920, 1080], 60_000, 60_000), Some(0), "3000x2000 unoffered: bounds fallback");
        // No modes at all: no exclusive pick (the caller stays borderless).
        assert_eq!(pick_exclusive(&[], [1920, 1080], bounds, 60_000, 60_000), None);
    }

    /// The exclusive picks of `reference/golden/display-settings/display-settings.json`: the framework's
    /// own `getBestFullscreenDisplayMode` on the SDL dummy driver's display (one 1920x1080@60 mode).
    /// Every target, offered or not, picks that mode; ours must agree mode for mode.
    #[test]
    fn exclusive_picks_match_the_framework_on_the_dummy_display() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/golden/display-settings/display-settings.json");
        let Ok(text) = std::fs::read_to_string(&path) else { return };
        let g: serde_json::Value = serde_json::from_str(&text).expect("display-settings golden");
        let ex = &g["exclusive_best_mode"];
        let display = &ex["sdl_dummy_displays"][0];
        let wh = |s: &str| -> [u32; 2] {
            let (w, h) = s.split_once('x').expect("WxH");
            [w.parse().unwrap(), h.parse().unwrap()]
        };
        let bounds_s = display["bounds"].as_str().unwrap();
        let bounds_xywh: Vec<&str> = bounds_s.split(',').collect();
        let bounds = wh(bounds_xywh[2]);
        let modes: Vec<([u32; 2], u32, u16)> = display["modes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| (wh(m["size"].as_str().unwrap()), (m["refresh_rate"].as_f64().unwrap() * 1000.0) as u32, m["bits_per_pixel"].as_u64().unwrap() as u16))
            .collect();
        let requested = modes[0].1;
        for row in ex["rows"].as_array().unwrap() {
            let target = wh(row["target"].as_str().unwrap());
            let picked = pick_exclusive(&modes, target, bounds, requested, requested).expect("a pick on the dummy display");
            assert_eq!(modes[picked].0, wh(row["picked"].as_str().unwrap()), "target {}", row["target"]);
            assert_eq!(modes[picked].1 as f64 / 1000.0, row["refresh_rate"].as_f64().unwrap(), "target {}", row["target"]);
        }
    }
}

mod ime_tests {
    use super::*;

    /// The candidate window follows the caret: a rect drawn inside the scaled view gains the view's corner in
    /// window pixels (the menu always; the listing/settings/options while they share the view under Everything
    /// scaling); a rect drawn over the whole window (`ExcludeOverlays`) gains nothing.
    #[test]
    fn ime_rectangles_gain_the_view_origin_exactly_when_drawn_in_the_view() {
        let view = Some([256.0, 108.0, 768.0, 504.0]);
        assert_eq!(ime_view_origin(true, true, view), (256.0, 108.0), "the menu screens sit in the view under ExcludeOverlays too");
        assert_eq!(ime_view_origin(true, false, view), (256.0, 108.0));
        assert_eq!(ime_view_origin(false, false, view), (256.0, 108.0), "an overlay in the shared view keeps the corner");
        assert_eq!(ime_view_origin(false, true, view), (0.0, 0.0), "an overlay over the whole window is already in window pixels");
        assert_eq!(ime_view_origin(true, false, None), (0.0, 0.0), "no view rect, no corner");
        assert_eq!(ime_view_origin(false, false, None), (0.0, 0.0));
    }
}

mod cursor_tests {
    use osu_app::game::cursor_after_options;

    #[test]
    fn closing_options_restores_what_the_screen_wants() {
        assert!(!cursor_after_options(None, true), "the menu draws its own cursor");
        assert!(cursor_after_options(Some(true), true));
        assert!(!cursor_after_options(Some(false), false));
        assert!(cursor_after_options(None, false));
    }
}

mod screenshot_key_tests {
    use osu_app::game::screenshot_key;
    use winit::keyboard::{KeyCode, PhysicalKey};

    const F12: PhysicalKey = PhysicalKey::Code(KeyCode::F12);

    #[test]
    fn the_press_takes_a_picture_wherever_the_game_is() {
        assert_eq!(screenshot_key(F12, KeyCode::F12, false, false, true, false), Some(true));
    }

    #[test]
    fn release_and_repeat_are_swallowed_without_a_picture() {
        assert_eq!(screenshot_key(F12, KeyCode::F12, false, false, false, false), Some(false));
        assert_eq!(screenshot_key(F12, KeyCode::F12, false, false, true, true), Some(false));
    }

    #[test]
    fn a_waiting_key_binding_row_gets_the_key() {
        assert_eq!(screenshot_key(F12, KeyCode::F12, false, true, true, false), None);
    }

    #[test]
    fn other_keys_and_ctrl_are_not_it() {
        assert_eq!(screenshot_key(PhysicalKey::Code(KeyCode::F11), KeyCode::F12, false, false, true, false), None);
        assert_eq!(screenshot_key(F12, KeyCode::F12, true, false, true, false), None);
        // a rebound screenshot key
        assert_eq!(screenshot_key(PhysicalKey::Code(KeyCode::F9), KeyCode::F9, false, false, true, false), Some(true));
    }
}

mod focus_tests {
    use osu_app::game::{FocusAction, FocusGuard, opening_window_size};
    use osu_app::settings::DisplayMode;
    use std::time::{Duration, Instant};
    use winit::dpi::PhysicalSize;

    #[test]
    fn exclusive_fullscreen_is_left_on_focus_loss_and_restored_on_return() {
        let (mut g, t) = (FocusGuard::default(), Instant::now());
        assert_eq!(g.on_focus(false, true, t), FocusAction::Minimise);
        // the minimise itself loses the focus again, now outside exclusive mode
        assert_eq!(g.on_focus(false, false, t), FocusAction::None);
        assert_eq!(g.on_focus(true, false, t), FocusAction::Restore);
        assert_eq!(g.on_focus(true, false, t), FocusAction::None, "restored once");
        // a flicker right after the restore does not minimise again; a later loss does
        assert_eq!(g.on_focus(false, true, t + Duration::from_millis(50)), FocusAction::None);
        assert_eq!(g.on_focus(false, true, t + Duration::from_secs(5)), FocusAction::Minimise);
    }

    #[test]
    fn windowed_and_borderless_keep_their_state_on_focus_loss() {
        let (mut g, t) = (FocusGuard::default(), Instant::now());
        assert_eq!(g.on_focus(false, false, t), FocusAction::None);
        assert_eq!(g.on_focus(true, false, t), FocusAction::None);
    }

    #[test]
    fn an_explicit_size_wins_over_the_saved_windowed_size() {
        let saved = [1366, 768];
        assert_eq!(opening_window_size(DisplayMode::Windowed, saved, Some((800, 600)), false), PhysicalSize::new(800, 600));
        assert_eq!(opening_window_size(DisplayMode::Windowed, saved, None, false), PhysicalSize::new(1366, 768));
        assert_eq!(opening_window_size(DisplayMode::Windowed, saved, Some((320, 200)), false), PhysicalSize::new(640, 480), "the windowed minimum still applies");
        assert_eq!(opening_window_size(DisplayMode::Borderless, saved, Some((800, 600)), true), PhysicalSize::new(1280, 960), "not windowed: the fixed start stands");
    }

    #[test]
    fn a_window_size_no_resize_event_reported_reaches_the_frame() {
        let mut g = FocusGuard::default();
        let (a, b) = (PhysicalSize::new(1920, 1080), PhysicalSize::new(1280, 720));
        assert_eq!(g.missed_resize(Some(a), a), None);
        assert_eq!(g.missed_resize(None, a), None, "nothing changed");
        assert_eq!(g.missed_resize(None, b), Some(b), "the window is now 1280x720 and no event said so");
        assert_eq!(g.missed_resize(None, b), None, "once");
        assert_eq!(g.missed_resize(None, PhysicalSize::new(0, 0)), None, "minimised");
    }
}
