//! The notification toasts (`osu_lazer::notification`) run headless: order, clicks, the close button, the timers, the progress bar, and a
//! render for a look. Skips (and says so) without `.assets/lazer`.
//!
//! The tree and pixels of a `SimpleNotification` are compared with the oracle in `notification_toast.rs`; this file holds what that run does not show
//! (clicks, the close button, the timers, progress notifications).

use osu_lazer::main_menu::events::load_fonts;
use osu_lazer::notification::{NotificationEvent, NotificationGlyphs, NotificationId, NotificationOverlay, NotificationSpec, ProgressState};
use osu_ui::*;
use std::path::PathBuf;

struct Rig {
    tree: Tree,
    input: InputManager,
    ov: NotificationOverlay,
    glyphs: NotificationGlyphs,
    t: f64,
}

fn rig() -> Option<Rig> {
    let assets = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.assets/lazer");
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return None;
    }
    let mut tree = Tree::new();
    tree.set_fonts(load_fonts(&assets));
    let root = tree.root();
    tree.set_size(root, v2(1366.0, 768.0));
    let glyphs = NotificationGlyphs::load(&assets);
    let ov = NotificationOverlay::new(&mut tree, root, glyphs.clone());
    Some(Rig { tree, input: InputManager::new(), ov, glyphs, t: 0.0 })
}

impl Rig {
    fn step(&mut self, dt: f64, inputs: &[Input]) {
        self.t += dt;
        self.tree.set_clock_time(ClockId(0), self.t);
        self.input.update(&mut self.tree, self.t, inputs);
        self.ov.update(&mut self.tree, &mut self.input, self.t);
        self.tree.update();
    }

    fn run(&mut self, ms: f64) {
        let mut left = ms;
        while left > 0.0 {
            self.step(10.0, &[]);
            left -= 10.0;
        }
    }

    fn post(&mut self, spec: NotificationSpec) -> NotificationId {
        let id = self.ov.post(&mut self.tree, &mut self.input, spec, self.t);
        self.step(1.0, &[]);
        id
    }

    fn centre_of(&self, n: NodeId) -> Vec2 {
        let r = self.tree.draw_rectangle(n);
        self.tree.to_screen_space(n, v2(r.x + r.w / 2.0, r.y + r.h / 2.0))
    }

    fn click(&mut self, at: Vec2) {
        self.step(10.0, &[Input::MouseMove(at)]);
        self.step(10.0, &[Input::MouseButton(MouseButton::Left, true)]);
        self.step(10.0, &[Input::MouseButton(MouseButton::Left, false)]);
    }
}

#[test]
fn newest_simple_notification_is_on_top_and_progress_goes_below() {
    let Some(mut r) = rig() else { return };
    let g = r.glyphs.clone();
    r.post(NotificationSpec::progress("Downloading update...", g.download.clone()));
    r.post(NotificationSpec::simple("first", g.info_circle.clone()));
    r.post(NotificationSpec::simple("second", g.info_circle.clone()));
    let texts = r.ov.texts(&r.tree);
    assert_eq!(texts.len(), 3);
    assert!(texts[0].contains("second") && texts[1].contains("first") && texts[2].contains("Downloading"), "{texts:?}");
    // the tray sits at the top right: 320 wide with a padding of 20
    let rect = r.tree.draw_rectangle(r.ov.root);
    let tl = r.tree.to_screen_space(r.ov.root, v2(rect.x, rect.y));
    assert_eq!((tl.x, tl.y, rect.w), (1366.0 - 320.0, 0.0, 320.0));
}

#[test]
fn clicking_activates_and_closes_a_simple_notification_but_not_a_progress_one() {
    let Some(mut r) = rig() else { return };
    let g = r.glyphs.clone();
    let mut spec = NotificationSpec::simple("Update ready to install. Click to restart!", g.check.clone());
    spec.sticky = true;
    let a = r.post(spec);
    r.run(600.0);
    let at = r.centre_of(r.ov.nodes(a).unwrap().0);
    assert!(r.ov.contains(&r.tree, at));
    r.click(at);
    assert_eq!(r.ov.take_events(), vec![NotificationEvent::Activated(a), NotificationEvent::Closed(a)]);
    r.run(300.0);
    assert!(r.ov.is_empty(), "the closed notification left the tree");

    let b = r.post(NotificationSpec::progress("Downloading update...", g.download.clone()));
    r.run(600.0);
    let at = r.centre_of(r.ov.nodes(b).unwrap().0);
    r.click(at);
    assert_eq!(r.ov.take_events(), vec![NotificationEvent::Activated(b)], "`Activated = () => false`: it stays");
    assert!(r.ov.is_open(b));
}

#[test]
fn the_close_button_cancels_a_running_download_and_closes_a_finished_notification() {
    let Some(mut r) = rig() else { return };
    let g = r.glyphs.clone();
    let b = r.post(NotificationSpec::progress("Downloading update...", g.download.clone()));
    r.ov.set_state(&mut r.tree, b, ProgressState::Active);
    r.run(600.0);
    let close = r.ov.nodes(b).unwrap().1;
    let at = r.centre_of(close);
    r.click(at);
    assert_eq!(r.ov.take_events(), vec![NotificationEvent::CancelRequested(b)]);
    assert_eq!(r.ov.state(b), Some(ProgressState::Cancelled));
    assert!(r.ov.is_open(b), "the host closes it (`FailDownload`)");
    r.ov.close(&mut r.tree, b, r.t);
    assert_eq!(r.ov.take_events(), vec![NotificationEvent::Closed(b)]);

    let s = r.post(NotificationSpec::simple("done", g.check.clone()));
    r.run(600.0);
    let at = r.centre_of(r.ov.nodes(s).unwrap().1);
    r.click(at);
    assert_eq!(r.ov.take_events(), vec![NotificationEvent::Closed(s)], "the close button does not activate");
}

#[test]
fn toasts_slide_away_after_their_time_unless_hovered_or_sticky() {
    let Some(mut r) = rig() else { return };
    let g = r.glyphs.clone();
    let quiet = r.post(NotificationSpec::progress("quiet", None));
    let important = r.post(NotificationSpec::simple("important", g.info_circle.clone()));
    let mut sticky = NotificationSpec::simple("sticky", g.info_circle.clone());
    sticky.sticky = true;
    let sticky = r.post(sticky);
    r.run(2400.0);
    assert!(r.ov.is_open(quiet));
    r.run(1300.0);
    assert!(r.ov.texts(&r.tree).iter().all(|t| !t.contains("quiet")), "the unimportant toast left after 2.5 s and its slide");
    assert!(r.ov.texts(&r.tree).iter().any(|t| t.contains("important")));
    // hover the important one past its 12 s: it waits
    let at = r.centre_of(r.ov.nodes(important).unwrap().0);
    r.step(10.0, &[Input::MouseMove(at)]);
    r.run(9000.0);
    assert!(r.ov.texts(&r.tree).iter().any(|t| t.contains("important")), "hovered toasts are not dismissed");
    r.step(10.0, &[Input::MouseMove(v2(5.0, 700.0))]);
    r.run(2000.0);
    assert!(r.ov.texts(&r.tree).iter().all(|t| !t.contains("important")));
    assert!(r.ov.is_open(sticky));
    r.run(30000.0);
    assert!(r.ov.is_open(sticky));
}

#[test]
fn the_progress_bar_follows_the_value() {
    let Some(mut r) = rig() else { return };
    let g = r.glyphs.clone();
    let b = r.post(NotificationSpec::progress("Downloading update...", g.download.clone()));
    r.ov.set_state(&mut r.tree, b, ProgressState::Active);
    r.ov.set_progress(&mut r.tree, b, 0.5);
    r.run(300.0);
    let fill = r.ov.bar_fill(b).unwrap();
    assert!((r.tree.node(fill).size.x - 0.5).abs() < 1e-4, "{}", r.tree.node(fill).size.x);
    let px = r.tree.draw_size(fill).x;
    let bar_px = r.tree.draw_size(r.tree.node(fill).parent.unwrap()).x;
    assert!((px / bar_px - 0.5).abs() < 0.01, "{px} of {bar_px}");
}

#[test]
fn pop_in_samples_are_debounced() {
    let Some(mut r) = rig() else { return };
    let g = r.glyphs.clone();
    r.post(NotificationSpec::simple("a", None));
    r.post(NotificationSpec::completion("b", &g));
    assert_eq!(r.ov.take_samples(), vec!["UI/notification-default"], "the second one is within 500 ms");
    r.run(600.0);
    r.post(NotificationSpec::completion("c", &g));
    assert_eq!(r.ov.take_samples(), vec!["UI/notification-done"]);
}

/// Renders the three notifications of the update flow over a dark picture, to look at (`OSU_NOTIFICATION_PNG=<path>` keeps the PNG) and to
/// check the box and the bar draw something.
#[test]
fn the_toasts_draw() {
    use osu_render::{RenderConfig, Renderer, Scene};
    let Some(mut r) = rig() else { return };
    let _one_at_a_time = crate::pixel_lock();
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1366, 768, RenderConfig { background: [0.1, 0.1, 0.12, 1.0], ..Default::default() })) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let g = r.glyphs.clone();
    let mut done = NotificationSpec::completion("Update ready to install. Click to restart!", &g);
    done.sticky = true;
    r.post(done);
    let b = r.post(NotificationSpec::progress("Downloading update...", g.download.clone()));
    r.ov.set_state(&mut r.tree, b, ProgressState::Active);
    r.ov.set_progress(&mut r.tree, b, 0.4);
    r.post(NotificationSpec::simple("You are running the latest release (2026.1206.1-beta).", g.check_circle.clone()));
    r.run(1500.0);
    let mut scene = Scene::new();
    Emitter::new().emit(&r.tree, &mut scene, EmitOptions::default());
    renderer.render(&scene).expect("render");
    let img = renderer.read_pixels().expect("pixels");
    if let Some(p) = std::env::var_os("OSU_NOTIFICATION_PNG") {
        img.save(p).expect("save");
    }
    // a toast's background (Background3 of the purple scheme) in the tray, the corner of the screen still the clear colour
    let px = |x: u32, y: u32| img.get_pixel(x, y).0;
    let bg = px(5, 700);
    let c = r.centre_of(r.ov.nodes(b).unwrap().0);
    let inside = px(c.x as u32 + 60, c.y as u32 - 8);
    assert_ne!(bg, inside, "{bg:?} vs {inside:?}");
}

/// lazer: `NotificationOverlayToastTray.forwardNotification`, `NotificationOverlay.PopIn`/`PopOut`, `markAllRead`, `updateCounts`: a toast
/// nobody clicked ends in the panel, unread, and opening and closing the panel reads it.
#[test]
fn a_toast_that_slides_away_waits_in_the_panel_unread_until_it_has_been_shown() {
    let Some(mut r) = rig() else { return };
    let root = r.tree.root();
    r.ov.attach_panel(&mut r.tree, &mut r.input, root);
    let g = r.glyphs.clone();
    r.post(NotificationSpec::simple("one", g.info_circle.clone()));
    let mut spec = NotificationSpec::simple("two", g.info_circle.clone());
    spec.important = false;
    r.post(spec);
    assert_eq!((r.ov.unread_count(), r.ov.toast_count()), (2, 2));
    // the unimportant one slides away after 2.5 s and 600 ms, the important one stays 12 s
    r.run(3300.0);
    assert_eq!(r.ov.texts(&r.tree).len(), 1, "only the important toast is left in the tray");
    assert!(!r.ov.is_empty());
    assert_eq!((r.ov.unread_count(), r.ov.toast_count()), (2, 1));
    // showing the panel flushes the toasts into it
    r.ov.show(&mut r.tree, r.t);
    r.run(1000.0);
    assert!(r.ov.is_empty(), "the tray has nothing left once the shadow faded");
    assert_eq!((r.ov.unread_count(), r.ov.toast_count()), (2, 0));
    // a post while the panel is shown goes straight into it
    let c = r.post(NotificationSpec::simple("three", g.info_circle.clone()));
    assert!(r.ov.is_open(c));
    assert!(r.ov.texts(&r.tree).is_empty(), "not in the tray");
    // hiding reads everything
    r.ov.hide(&mut r.tree, r.t);
    assert_eq!(r.ov.unread_count(), 0);
}
