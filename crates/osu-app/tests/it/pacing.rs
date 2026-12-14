use osu_app::pacing::{Visibility, pace_cap_of};
use winit::event::WindowEvent;

#[test]
fn visibility_follows_occluded_and_resize_events() {
    let mut v = Visibility::default();
    assert!(!v.occluded());
    assert!(v.on_event(&WindowEvent::Occluded(true)));
    assert!(v.occluded());
    assert!(v.on_event(&WindowEvent::Occluded(false)));
    assert!(!v.occluded());
    assert!(v.on_event(&WindowEvent::Resized(winit::dpi::PhysicalSize::new(0, 0))));
    assert!(v.occluded(), "a zero size is the minimised window");
    assert!(v.on_event(&WindowEvent::Resized(winit::dpi::PhysicalSize::new(800, 600))));
    assert!(!v.occluded());
}

#[test]
fn the_menu_pace_cap_prefers_an_explicit_cap() {
    assert_eq!(pace_cap_of(Some(144.0), 60.0), Some(144.0));
    // No explicit cap: the monitor's refresh, clamped to [60, 240] (not twice the refresh).
    assert_eq!(pace_cap_of(None, 60.0), Some(60.0));
    assert_eq!(pace_cap_of(None, 144.0), Some(144.0));
    assert_eq!(pace_cap_of(None, 30.0), Some(60.0));
    assert_eq!(pace_cap_of(None, 280.0), Some(240.0));
}
