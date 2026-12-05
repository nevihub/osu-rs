//! Unit tests of the carousel drawables' maths and a headless run of the slice.

use super::panel::flash_interval;
use super::synthetic::synthetic_library;
use super::view::{damp_continuously, offset_x};

#[test]
fn offset_is_smallest_at_the_centre_and_grows_outwards() {
    // lazer: Carousel.offsetX: dist 0 is the centre of the carousel
    let half = 300.0;
    assert_eq!(offset_x(0.0, half), 0.0);
    assert!(offset_x(1.0, half) > offset_x(0.0, half));
    // the circle is clamped where the discriminant would turn negative
    assert_eq!(offset_x(10.0, half), 3.0 * half);
}

#[test]
fn damping_halves_the_distance_every_half_time() {
    let v = damp_continuously(0.0, 100.0, 50.0, 50.0);
    assert!((v - 50.0).abs() < 1e-9, "{v}");
    let v = damp_continuously(0.0, 100.0, 50.0, 100.0);
    assert!((v - 75.0).abs() < 1e-9, "{v}");
}

#[test]
fn flash_interval_follows_the_prime_factors_of_the_bar() {
    // lazer: PulsatingBox.getFlashInterval, 4/4: layer 0 flashes every beat, 1 every 2nd, 2 every 4th, then doubles
    let v: Vec<i64> = (0..4).map(|d| flash_interval(d, 4)).collect();
    assert_eq!(v, vec![1, 2, 4, 8]);
    // 3/4: every beat, every 3rd, then 2 once the factors are used up
    let v: Vec<i64> = (0..3).map(|d| flash_interval(d, 3)).collect();
    assert_eq!(v, vec![1, 3, 6]);
}

/// The slice builds panels for the display range, moves them with the scroll and drops the expired ones (needs `.assets/lazer` for the fonts).
#[test]
fn slice_shows_panels_around_the_selection() {
    use super::slice::{SliceConfig, SongSelectSlice};
    let assets = std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../.assets/lazer"));
    if !assets.exists() {
        eprintln!("skipped: {} is missing", assets.display());
        return;
    }
    let cfg = SliceConfig { width: 1920, height: 1080, snapshot_times: Vec::new(), assets, sets: synthetic_library(200, 3), select: Some((100, 0)) };
    let mut s = SongSelectSlice::new(cfg);
    for i in 0..250 {
        s.step(i as f64 * 4.0);
    }
    let n = s.view.panel_count();
    assert!((8..=40).contains(&n), "panels alive: {n}");
    // scrolling replaces the panels without leaking the old ones
    for i in 250..600 {
        if i % 10 == 0 {
            s.model.on_scroll(-1.0);
        }
        s.step(i as f64 * 4.0);
    }
    let m = s.view.panel_count();
    assert!((8..=40).contains(&m), "panels alive after scrolling: {m}");
}
