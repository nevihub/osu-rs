use osu_app::anim::*;

#[test]
fn kiai_tint_adds_to_dark_colours() {
    // R+G+B = 300 -> add 25; black -> add 300 capped at 255.
    let t = kiai_tint([100.0 / 255.0, 100.0 / 255.0, 100.0 / 255.0]);
    assert!((t[0] - 125.0 / 255.0).abs() < 1e-6);
    assert_eq!(kiai_tint([0.0, 0.0, 0.0]), [1.0, 1.0, 1.0]);
}

// Object at start 1000 ms, preempt 600, fade-in 400 (AR 9): appears at 400.
fn look(t: f64) -> Option<CircleLook> {
    circle_look(t, 1000.0, 600.0, 400.0)
}

#[test]
fn not_drawn_before_appear() {
    assert!(look(399.0).is_none());
}

#[test]
fn fade_and_approach_100ms_after_appear() {
    // t = 500: circle alpha 100/400; approach scale 4 - 3 * 100/600; approach alpha 0.9 * 100/min(800, 600).
    let l = look(500.0).unwrap();
    assert!((l.alpha - 0.25).abs() < 1e-6);
    let a = l.approach.unwrap();
    assert!((a.scale - 3.5).abs() < 1e-5);
    assert!((a.alpha - 0.15).abs() < 1e-5);
    assert!((l.dim - 195.0 / 255.0).abs() < 1e-6);
}

#[test]
fn fade_and_approach_100ms_before_hit() {
    // t = 900: fully faded in; approach scale 4 - 3 * 500/600 = 1.5; approach alpha 0.9 * 500/600 = 0.75.
    let l = look(900.0).unwrap();
    assert_eq!(l.alpha, 1.0);
    let a = l.approach.unwrap();
    assert!((a.scale - 1.5).abs() < 1e-5);
    assert!((a.alpha - 0.75).abs() < 1e-6);
    // Dim lifted: 400 ms before the hit the 100 ms ramp starts (t 600..700), so at 900 it is white.
    assert_eq!(l.dim, 1.0);
}

#[test]
fn a_dimmed_combo_colour_is_the_product_in_linear_light() {
    // lazer's oracle: the combo colour (0.0734, 0.5065, 1.0417) under the dim 195/255 draws (0.0448, 0.3812, 0.7971)
    let t = tinted([0.0734, 0.5065, 1.0417], 195.0 / 255.0);
    for (got, want) in t.iter().zip([0.0448, 0.3812, 0.7971]) {
        assert!((got - want).abs() < 6e-4, "{t:?}");
    }
    assert_eq!(tinted([0.2, 0.4, 0.6], 1.0), [0.2, 0.4, 0.6]);
    assert_eq!(tinted([1.0, 1.0, 1.0], 0.5), [0.5, 0.5, 0.5]);
    assert_eq!(tinted_by([0.2, 1.0, 0.6], [1.0, 0.5, 1.0]), [0.2, 0.5, 0.6]);
}

#[test]
fn dim_ramp_midpoint() {
    let l = look(650.0).unwrap();
    // halfway in linear light, not in the encoded value
    let from = linear_from_srgb(195.0 / 255.0);
    let want = srgb_from_linear(from + (1.0 - from) * 0.5) as f32;
    assert!((l.dim - want).abs() < 1e-6);
    assert!(l.dim > ((195.0 / 255.0 + 1.0) / 2.0) as f32, "linear-light midpoint is brighter than the encoded one");
}

#[test]
fn hit_piece_fades_over_800_ms() {
    let l = look(1000.0).unwrap();
    assert_eq!(l.alpha, 1.0);
    assert!(l.approach.is_none());
    assert_eq!(l.since_hit, Some(0.0));
    let mid = look(1400.0).unwrap();
    assert!((mid.alpha - 0.25).abs() < 1e-6, "OutQuad at 0.5 is 0.75, so alpha 0.25: {}", mid.alpha);
    assert!(look(1799.0).unwrap().alpha < 0.01);
    assert!(look(1800.0).is_none());
}

#[test]
fn spinner_grows_in_two_steps_and_pops_out() {
    // preempt 600: appears at 400, starts growing at 700, 0.2 by 850, full by 1300.
    assert_eq!(spinner_scales(699.0, 1000.0, 3000.0, 600.0), (0.0, 0.0));
    let (d, c) = spinner_scales(900.0, 1000.0, 3000.0, 600.0);
    assert!((d - 0.2).abs() < 1e-3 && (c - 0.3).abs() < 1e-3);
    let (d, c) = spinner_scales(2000.0, 1000.0, 3000.0, 600.0);
    assert!((d - 1.0).abs() < 1e-3 && (c - 0.8).abs() < 1e-3);
    let (d, _) = spinner_scales(3320.0, 1000.0, 3000.0, 600.0);
    assert!((d - 1.2).abs() < 1e-3);
}

#[test]
fn snaking_in_takes_a_third_of_preempt() {
    // slider start 1000, preempt 600: snake-in from 400 to 600.
    let r = |t| snake_range(t, 1000.0, 600.0, 1, 0, 0.0, (true, true));
    assert_eq!(r(400.0), (0.0, 0.0));
    assert!((r(500.0).1 - 0.5).abs() < 1e-12);
    assert_eq!(r(700.0), (0.0, 1.0));
}

#[test]
fn snaking_out_on_last_span() {
    // Single span, half way: the tail end of the body is gone up to 0.5.
    assert_eq!(snake_range(1500.0, 1000.0, 600.0, 1, 0, 0.5, (true, true)), (0.5, 1.0));
    // Two spans, second span (odd) going back: body shrinks from the far end.
    assert_eq!(snake_range(1500.0, 1000.0, 600.0, 2, 1, 0.25, (true, true)), (0.0, 0.25));
}

#[test]
fn snaking_off_shows_the_whole_body() {
    // Snaking in off: the body is whole from the moment it appears.
    assert_eq!(snake_range(400.0, 1000.0, 600.0, 1, 0, 0.0, (false, true)), (0.0, 1.0));
    assert_eq!(snake_range(500.0, 1000.0, 600.0, 1, 0, 0.0, (false, true)), (0.0, 1.0));
    // Snaking out off: no retracting on the last span, either direction.
    assert_eq!(snake_range(1500.0, 1000.0, 600.0, 1, 0, 0.5, (true, false)), (0.0, 1.0));
    assert_eq!(snake_range(1500.0, 1000.0, 600.0, 2, 1, 0.25, (true, false)), (0.0, 1.0));
    // Both off on the last span: still whole.
    assert_eq!(snake_range(1500.0, 1000.0, 600.0, 1, 0, 0.5, (false, false)), (0.0, 1.0));
    // Snaking in off, out on: the last span still retracts.
    assert_eq!(snake_range(1500.0, 1000.0, 600.0, 1, 0, 0.5, (false, true)), (0.5, 1.0));
    // The body's 40 ms fade after a hit head needs snaking out on.
    assert!((slider_body_alpha(2020.0, 1000.0, 2000.0, 600.0, 400.0, true, false) - 1.0).abs() < 1e-6);
    assert!((slider_body_alpha(2020.0, 1000.0, 2000.0, 600.0, 400.0, true, true) - 0.5).abs() < 1e-6);
    // The first repeat's arrow waits for the snaking only when snaking in is on.
    assert_eq!(arrow_alpha(500.0, 400.0, 0, 600.0, 1000.0, true), 0.0);
    assert!(arrow_alpha(500.0, 400.0, 0, 600.0, 1000.0, false) > 0.0);
}

#[test]
fn hit_animations_off_fades_the_piece_over_60_ms() {
    // On: no extra fade at any moment.
    assert_eq!(hit_root_fade(Some(30.0), true), 1.0);
    assert_eq!(hit_root_fade(Some(600.0), true), 1.0);
    // Off: `FadeOut(60, Out)` from the hit, on a pending piece nothing.
    assert_eq!(hit_root_fade(None, false), 1.0);
    assert!((hit_root_fade(Some(0.0), false) - 1.0).abs() < 1e-6);
    assert!((hit_root_fade(Some(30.0), false) - 0.25).abs() < 1e-6);
    assert_eq!(hit_root_fade(Some(60.0), false), 0.0);
    assert_eq!(hit_root_fade(Some(600.0), false), 0.0);
}

#[test]
fn easing_end_points() {
    assert_eq!(out_quint(0.0), 0.0);
    assert!((out_quint(1.0) - 1.0).abs() < 1e-12);
    assert!((out_quad(0.5) - 0.75).abs() < 1e-12);
    assert!(out_elastic_half(0.0).abs() < 1e-9);
    assert!((out_elastic_half(1.0) - 1.0).abs() < 1e-9);
}

#[test]
fn follow_circle_grows_then_shrinks() {
    assert_eq!(follow_look(900.0, 1000.0, 2000.0, None), None);
    let (s, a) = follow_look(2000.0, 1000.0, 2000.0, None).unwrap();
    assert!((s - FOLLOW_AREA).abs() < 1e-3 && (a - 1.0).abs() < 1e-3);
    let (s, a) = follow_look(2150.0, 1000.0, 2000.0, None).unwrap();
    assert!(s < FOLLOW_AREA && s > 1.0 && a < 0.01);
}

#[test]
fn tick_pops_in_and_fades_on_hit() {
    let (a, s) = tick_look(1075.0, 1000.0, 1500.0).unwrap();
    assert!((a - 0.5).abs() < 1e-6 && s > 0.5);
    assert!(tick_look(1650.0, 1000.0, 1500.0).is_none());
}

#[test]
fn missed_circle_fades_out_in_100_ms_from_the_miss() {
    // Object at 1000 ms, preempt 600, fade-in 400; missed at 1166.
    let at = |t: f64| circle_look_fate(t, 1000.0, Fate::Miss(1166.0), 600.0, 400.0);
    assert!((at(1100.0).unwrap().alpha - 1.0).abs() < 1e-6);
    assert!((at(1216.0).unwrap().alpha - 0.5).abs() < 1e-6);
    assert!(at(1266.0).is_none());
    // Never shown as hit, and the approach circle is gone 50 ms after the start time.
    assert!(at(1216.0).unwrap().since_hit.is_none());
    assert_eq!(at(1060.0).unwrap().approach.unwrap().alpha, 0.0);
}

#[test]
fn pending_circle_waits_after_its_start_time() {
    let l = circle_look_fate(1100.0, 1000.0, Fate::Pending, 600.0, 400.0).unwrap();
    assert_eq!(l.alpha, 1.0);
    assert!(l.since_hit.is_none());
}

#[test]
fn follow_circle_follows_press_release_and_end() {
    let ev = [FollowEvent::Press(1000.0), FollowEvent::Release(1500.0), FollowEvent::Press(1700.0), FollowEvent::End(2400.0)];
    assert_eq!(follow_from_events(&ev, 999.0), (1.0, 0.0));
    let (s, a) = follow_from_events(&ev, 1300.0);
    assert!((s - FOLLOW_AREA).abs() < 0.01 && a > 0.99);
    // 150 ms after the release it has faded out, grown to 1.2 times.
    let (s, a) = follow_from_events(&ev, 1650.0);
    assert!(a < 0.01 && (s - FOLLOW_AREA * 1.2).abs() < 0.05, "{s} {a}");
    // Pressed again while invisible: starts from scale 1.
    let (s, _) = follow_from_events(&ev, 1700.0);
    assert!((s - 1.0).abs() < 1e-4);
    let (s, a) = follow_from_events(&ev, 2800.0);
    assert!((s - 1.0).abs() < 0.01 && a < 0.01);
}

#[test]
fn follow_circle_pulses_on_a_tick_only_when_grown() {
    let grown = [FollowEvent::Press(0.0), FollowEvent::Tick(1000.0)];
    let (peak, _) = follow_from_events(&grown, 1040.0);
    assert!((peak - FOLLOW_AREA * 1.08).abs() < 1e-3);
    let early = [FollowEvent::Press(0.0), FollowEvent::Tick(20.0)];
    let (s, _) = follow_from_events(&early, 60.0);
    assert!(s < FOLLOW_AREA, "{s}");
}
