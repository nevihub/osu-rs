use osu_app::input::InputFrame;
use osu_app::legacy::overlay::KeyOverlay;

fn input(z: bool, x: bool, l: bool, r: bool) -> InputFrame {
    InputFrame { z, x, mouse_left: l, mouse_right: r, ..Default::default() }
}

#[test]
fn the_cursor_expands_from_the_time_of_the_press_and_starts_over_on_a_second_button() {
    let mut k = KeyOverlay::new();
    assert_eq!(k.cursor.scale(0.0), 1.0);
    k.observe(&input(true, false, false, false), 1000.0);
    assert_eq!(k.cursor.scale(1000.0), 1.0);
    assert!((k.cursor.scale(1100.0) - 1.3).abs() < 1e-6);
    // 50 ms in: 1 + 0.3 * (1 - 0.5^2)
    assert!((k.cursor.scale(1050.0) - 1.225).abs() < 1e-5);
    // the other button goes down while the first is held: Expand again, from 1
    k.observe(&input(true, true, false, false), 1200.0);
    assert_eq!(k.cursor.scale(1200.0), 1.0);
    // letting go of one keeps it expanded
    k.observe(&input(false, true, false, false), 1400.0);
    assert!((k.cursor.scale(1400.0) - 1.3).abs() < 1e-6);
    // the mouse button is the same action as the key: pressing it is a new press of the left button
    k.observe(&input(false, true, true, false), 1450.0);
    assert_eq!(k.cursor.scale(1450.0), 1.0);
    assert!((k.cursor.scale(1500.0) - 1.225).abs() < 1e-5);
    // both gone: contract from where it stood
    k.observe(&input(false, false, false, false), 1500.0);
    assert!((k.cursor.scale(1550.0) - 1.05625).abs() < 1e-4);
    assert_eq!(k.cursor.scale(1700.0), 1.0);
}

#[test]
fn a_press_counts_once_however_long_it_is_held() {
    let mut k = KeyOverlay::new();
    k.observe(&input(true, false, false, false), 100.0);
    k.observe(&input(true, false, false, false), 120.0);
    k.observe(&input(false, false, false, false), 150.0);
    k.observe(&input(true, true, false, false), 200.0);
    assert_eq!(k.count, [2, 1, 0, 0]);
    assert_eq!(k.down, [true, true, false, false]);
}

#[test]
fn a_press_in_break_time_moves_the_key_but_is_not_counted() {
    // lazer: InputTrigger.Activate adds to the count only while `IsCounting`; the key still goes down (and up)
    let mut k = KeyOverlay::new();
    k.observe_counting(&input(true, false, false, false), 100.0, false);
    assert_eq!(k.count, [0, 0, 0, 0]);
    assert_eq!(k.down, [true, false, false, false]);
    k.observe_counting(&input(false, false, false, false), 150.0, false);
    k.observe_counting(&input(true, false, false, false), 200.0, true);
    assert_eq!(k.count, [1, 0, 0, 0]);
}

#[test]
fn a_reset_forgets_the_counts_and_takes_held_keys_as_held() {
    let mut k = KeyOverlay::new();
    k.observe(&input(true, true, false, false), 10.0);
    k.reset(&input(true, false, false, false));
    assert_eq!(k.count, [0; 4]);
    k.observe(&input(true, false, false, false), 20.0);
    assert_eq!(k.count, [0; 4], "still held, not a press");
    k.observe(&input(false, false, false, false), 30.0);
    k.observe(&input(true, false, false, false), 40.0);
    assert_eq!(k.count[0], 1);
}

#[test]
fn a_key_shrinks_to_point_eight_in_160_ms_and_grows_back() {
    let mut k = KeyOverlay::new();
    assert_eq!(k.scale(0, 0.0), 1.0);
    k.observe(&input(true, false, false, false), 1000.0);
    assert!((k.scale(0, 1000.0) - 1.0).abs() < 1e-6);
    assert!((k.scale(0, 1160.0) - 0.8).abs() < 1e-6);
    // Let go half way: the scale grows back from where it was.
    k.observe(&input(false, false, false, false), 1080.0);
    let mid = k.scale(0, 1080.0);
    assert!(mid > 0.8 && mid < 1.0, "{mid}");
    assert!((k.scale(0, 1240.0) - 1.0).abs() < 1e-6);
}

#[test]
fn the_count_replaces_the_name_after_the_first_press() {
    let mut k = KeyOverlay::new();
    assert_eq!(k.count_alpha(2, 5.0), 0.0);
    k.observe(&input(false, false, true, false), 500.0);
    assert_eq!(k.count_alpha(2, 500.0), 0.0);
    assert_eq!(k.count_alpha(2, 700.0), 1.0);
    assert_eq!(k.count_alpha(0, 700.0), 0.0);
}
