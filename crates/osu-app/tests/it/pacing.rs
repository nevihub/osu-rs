use osu_app::pacing::Visibility;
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
