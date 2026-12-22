use super::*;

#[test]
fn the_intro_is_closed_then_open() {
    let shut = layout_at(0.0);
    assert_eq!(shut.open, 0.0);
    assert_eq!(shut.cookie_center, [COOKIE_CLOSED_X, 540.0]);
    let mid = layout_at(INTRO_HOLD_MS + INTRO_SLIDE_MS / 2.0);
    assert!((mid.open - 0.75).abs() < 1e-6, "ease-out: three quarters open half-way through the slide, got {}", mid.open);
    assert!(mid.cookie_center[0] > COOKIE_OPEN_X && mid.cookie_center[0] < COOKIE_CLOSED_X);
    let open = layout_at(INTRO_HOLD_MS + INTRO_SLIDE_MS);
    assert_eq!(open.open, 1.0);
    assert_eq!(open.cookie_center, [COOKIE_OPEN_X, 540.0]);
    assert_eq!(layout_at(120_000.0).open, 1.0, "later visits stay open");
}

#[test]
fn the_pulse_rises_over_the_beat_and_snaps_back() {
    // Measured in stable: a linear rise of about 2.5 % per beat, back at rest on the beat itself.
    assert!((pulse_scale(0.0, 500.0) - 1.0).abs() < 1e-6);
    assert!((pulse_scale(250.0, 500.0) - 1.0125).abs() < 1e-6);
    assert!((pulse_scale(500.0, 500.0) - 1.025).abs() < 1e-6);
    assert!((pulse_scale(2000.0, 500.0) - 1.025).abs() < 1e-6, "clamped at the top until the next beat");
    assert_eq!(pulse_scale(100.0, 0.0), 1.0, "no beat length, no pulse");
}

#[test]
fn measured_open_and_close_slide_durations() {
    // Open: about 430 ms, three quarters travelled half-way (ease-out); shut again well after.
    assert_eq!(INTRO_SLIDE_MS, 430.0);
    assert_eq!(CLOSE_SLIDE_MS, 1830.0);
    let t0 = Instant::now();
    let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
    assert_eq!(m.layout(t0).open, 1.0, "long-open menu starts open");
    m.toggle_cookie(t0);
    let mid_close = m.layout(t0 + Duration::from_millis((CLOSE_SLIDE_MS / 2.0) as u64));
    assert!((mid_close.open - 0.25).abs() < 0.02, "half-way through the measured close, a quarter remains, got {}", mid_close.open);
    assert_eq!(m.layout(t0 + Duration::from_millis(CLOSE_SLIDE_MS as u64)).open, 0.0, "shut at the measured close length");
    let t1 = t0 + Duration::from_millis(CLOSE_SLIDE_MS as u64);
    m.toggle_cookie(t1);
    assert_eq!(m.layout(t1 + Duration::from_millis(INTRO_SLIDE_MS as u64)).open, 1.0, "open again at the measured open length");
}

#[test]
fn the_loader_minimum_is_the_measured_wipe_length() {
    assert_eq!(LOADER_MIN_MS, 230.0, "the measured song-select wipe length");
}

#[test]
fn buttons_sit_where_the_capture_measured_them() {
    let v = View::new(1920.0, 1080.0);
    assert_eq!((button_rect(&v, MainButton::Play).y, button_rect(&v, MainButton::Play).h), (262.0, 118.0));
    assert_eq!(button_rect(&v, MainButton::Options).y, 408.0);
    assert_eq!(button_rect(&v, MainButton::Exit).y, 554.0);
    assert_eq!(hit_button(&v, 1.0, 1300.0, 321.0), Some(MainButton::Play));
    assert_eq!(hit_button(&v, 1.0, 1300.0, 467.0), Some(MainButton::Options));
    assert_eq!(hit_button(&v, 1.0, 1300.0, 613.0), Some(MainButton::Exit));
    assert_eq!(hit_button(&v, 1.0, 1300.0, 394.0), None, "the gap between the stacked bars takes no click");
    assert_eq!(hit_button(&v, 0.0, 1300.0, 321.0), None, "the bars take no clicks while shut");
    assert_eq!(hit_button(&v, 0.5, 1300.0, 321.0), None, "nor while sliding");
}

#[test]
fn the_cookie_hit_follows_the_layout() {
    let v = View::new(1920.0, 1080.0);
    let shut = layout_at(0.0);
    assert!(hit_cookie(&v, shut, 1.0, 960.0, 540.0));
    assert!(hit_cookie(&v, shut, 1.0, 1200.0, 540.0), "the shut cookie reaches x 1200 (960 + 240)");
    assert!(!hit_cookie(&v, shut, 1.0, 960.0 + COOKIE_RADIUS + 2.0, 540.0));
    let open = layout_at(10_000.0);
    assert!(hit_cookie(&v, open, 1.0, 690.0, 540.0));
    assert!(!hit_cookie(&v, open, 1.0, 690.0 + COOKIE_RADIUS + 2.0, 540.0));
}

#[test]
fn the_loader_asks_once_and_waits_for_its_minimum() {
    let t0 = Instant::now();
    let mut l = StableLoader::new(t0, "Title".into(), false);
    assert!(l.take_prepare());
    assert!(!l.take_prepare(), "the load is asked for once");
    assert!(!l.ready(t0 + Duration::from_secs(5), true), "not ready before the play is loaded");
    l.mark_loaded();
    assert!(!l.ready(t0, true), "nor before the minimum showing time");
    assert!(l.ready(t0 + Duration::from_millis(LOADER_MIN_MS as u64), true));
    l.fast = true;
    assert!(l.ready(t0, true) && !l.ready(t0, false));
}

#[test]
fn welcome_is_taken_once_and_the_cookie_click_opens() {
    let t0 = Instant::now();
    let mut m = StableMain::new(t0);
    assert!(m.take_welcome());
    assert!(!m.take_welcome());
    assert_eq!(m.layout(t0).open, 0.0);
    m.open_now(t0);
    assert_eq!(m.layout(t0).open, 1.0);
}

#[test]
fn play_swaps_to_the_solo_row_and_esc_swaps_back() {
    // Measured in stable: the swap cross-fades in about 170 ms (frames at 30 fps, t=50.83..50.97 in the
    // walkthrough), ease-out like the cookie slide but far quicker than its 430 ms.
    assert_eq!(ROW_SWAP_MS, 170.0);
    let t0 = Instant::now();
    let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
    assert_eq!(m.layout(t0).row, MenuRow::Main);
    assert_eq!(m.layout(t0).row_blend, 0.0);
    assert!(!m.press_escape(t0), "Esc on the first row does nothing (Exit quits there)");
    assert!(m.open_play_row(t0), "Play starts the swap to the Solo row");
    assert!(!m.open_play_row(t0), "and not again while heading there");
    let mid = m.layout(t0 + Duration::from_millis((ROW_SWAP_MS / 2.0) as u64));
    assert_eq!(mid.row, MenuRow::Play);
    assert!((mid.row_blend - 0.75).abs() < 1e-6, "ease-out: three quarters swapped half-way, got {}", mid.row_blend);
    let done = t0 + Duration::from_millis(ROW_SWAP_MS as u64);
    assert_eq!(m.layout(done).row_blend, 1.0, "the Solo row is fully in at the measured swap length");
    assert!(m.press_escape(done), "Esc on the Solo row goes back, like Back");
    let back = done + Duration::from_millis(ROW_SWAP_MS as u64);
    assert_eq!(m.layout(back).row, MenuRow::Main);
    assert_eq!(m.layout(back).row_blend, 0.0, "the first row is fully back at the measured swap length");
    assert!(!m.press_escape(back), "Esc there does nothing again");
}

#[test]
fn reversing_mid_swap_settles_back_on_the_first_row() {
    let t0 = Instant::now();
    let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
    assert!(m.open_play_row(t0));
    let half = t0 + Duration::from_millis((ROW_SWAP_MS / 2.0) as u64);
    assert!(m.press_escape(half), "Esc mid-swap reverses it");
    // The way back is the distance still to travel (blend 0.75) at the same rate: settled 0.75 swaps later
    // (plus a few ms: the duration truncates to whole ms, leaving the blend a hair above 0 at the mark).
    let settled = half + Duration::from_millis((ROW_SWAP_MS * 0.75) as u64 + 5);
    assert_eq!(m.layout(settled).row, MenuRow::Main);
    assert_eq!(m.layout(settled).row_blend, 0.0);
}

#[test]
fn the_solo_row_sits_where_the_capture_measured_it() {
    let v = View::new(1920.0, 1080.0);
    assert_eq!((sub_button_rect(&v, SubButton::Solo).y, sub_button_rect(&v, SubButton::Solo).h), (336.0, 118.0));
    assert_eq!(sub_button_rect(&v, SubButton::Multi).y, 482.0);
    assert_eq!(sub_button_rect(&v, SubButton::Back).y, 628.0);
    assert_eq!(hit_sub_button(&v, 1.0, 1300.0, 395.0), Some(SubButton::Solo));
    assert_eq!(hit_sub_button(&v, 1.0, 1300.0, 541.0), Some(SubButton::Multi));
    assert_eq!(hit_sub_button(&v, 1.0, 1300.0, 687.0), Some(SubButton::Back));
    assert_eq!(hit_sub_button(&v, 1.0, 1300.0, 467.0), None, "the gap between the Solo row's bars takes no click");
    assert_eq!(hit_sub_button(&v, 0.5, 1300.0, 395.0), None, "nor while the bars are sliding out");
    // The centred three-bar block: the Solo row's middle bar sits on the menu's centre line (540).
    assert_eq!(sub_button_rect(&v, SubButton::Multi).y + BUTTON_H / 2.0, 541.0);
}

#[test]
fn hit_bar_only_takes_the_settled_rows_bars() {
    let v = View::new(1920.0, 1080.0);
    let t0 = Instant::now();
    let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
    // First row settled: its bars, not the Solo row's (Solo's centre y=395 lies in no first-row bar).
    let main = m.layout(t0);
    assert_eq!(hit_bar(&v, main, 1300.0, 321.0), Some(BarHit::Main(MainButton::Play)));
    assert_eq!(hit_bar(&v, main, 1300.0, 395.0), None);
    // Mid-swap (half-way, blend 0.75): neither row takes clicks.
    assert!(m.open_play_row(t0));
    let mid = m.layout(t0 + Duration::from_millis((ROW_SWAP_MS / 2.0) as u64));
    assert_eq!(hit_bar(&v, mid, 1300.0, 395.0), None, "no Solo click while the rows are still cross-fading");
    assert_eq!(hit_bar(&v, mid, 1300.0, 321.0), None, "nor a Play click");
    // Settled on the Solo row: its bars (greyed Multi included, so it takes the click and does nothing),
    // and the first row's Play bar (y=321, above Solo) takes nothing.
    let sub = m.layout(t0 + Duration::from_millis(ROW_SWAP_MS as u64));
    assert_eq!(hit_bar(&v, sub, 1300.0, 395.0), Some(BarHit::Sub(SubButton::Solo)));
    assert_eq!(hit_bar(&v, sub, 1300.0, 541.0), Some(BarHit::Sub(SubButton::Multi)));
    assert_eq!(hit_bar(&v, sub, 1300.0, 687.0), Some(BarHit::Sub(SubButton::Back)));
    assert_eq!(hit_bar(&v, sub, 1300.0, 321.0), None, "the first row is gone under the Solo row");
    // Bars shut: nothing takes clicks on either row.
    let shut = Layout { open: 0.0, ..sub };
    assert_eq!(hit_bar(&v, shut, 1300.0, 395.0), None);
}

#[test]
fn every_bar_has_its_tooltip_line() {
    // Play's line is read off the hovered bar in the walkthrough (t=29.0); the rest are plain wordings
    // (no other bar is hovered in any capture), marked `shortcut:` at their match arms.
    assert_eq!(MainButton::Play.tooltip(), "Enjoy some beat-clicking action!");
    let texts: Vec<&str> = MainButton::ALL.iter().map(|b| b.tooltip()).chain(SubButton::ALL.iter().map(|b| b.tooltip())).collect();
    assert!(texts.iter().all(|t| !t.is_empty()), "no bar is without a tooltip line: {texts:?}");
    let mut seen = std::collections::HashSet::new();
    assert!(texts.iter().all(|t| seen.insert(*t)), "no two bars share a line: {texts:?}");
    assert!(SubButton::Solo.enabled() && SubButton::Back.enabled(), "Solo and Back act");
    assert!(!SubButton::Multi.enabled(), "Multi is greyed out of scope (online play)");
}

#[test]
fn shutting_the_cookie_returns_to_the_first_row() {
    let t0 = Instant::now();
    let mut m = StableMain::new(t0 - Duration::from_millis(60_000));
    assert!(m.open_play_row(t0));
    let t1 = t0 + Duration::from_millis(ROW_SWAP_MS as u64);
    assert_eq!(m.layout(t1).row, MenuRow::Play);
    m.toggle_cookie(t1);
    assert_eq!(m.row(), MenuRow::Main, "shutting the bars drops back to the first row");
    assert_eq!(m.layout(t1).row_blend, 0.0);
}
