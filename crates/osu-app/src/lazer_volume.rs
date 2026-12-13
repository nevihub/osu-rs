//! Presentation=Lazer: lazer's volume overlay (ported in `osu_lazer::volume`) above every screen, and the global volume bindings of `OsuGame`.
//!
//! lazer: osu.Game/OsuGame.cs (`volume` added to the overlay content, `Add(new ScrollAdjustsVolume(requireAltPressed: true))`,
//! `OnPressed(GlobalAction.IncreaseVolume ...)`), osu.Game/Input/Bindings/GlobalActionContainer.cs (the default keys: `Alt+Up`,
//! `Alt+Down`, `Alt+Left`, `Alt+Right`, `Ctrl+F4`), osu.Game/Overlays/Volume/ScrollAdjustsVolume.cs.
//!
//! Like the toolbar it has its own tree and input manager. It takes the pointer only over itself while it shows. The meters' values are the
//! settings (`master`, `music`, `sample`, `effects` = lazer's hit sound volume); a change the meters make is written to the settings, a change
//! the settings panel makes shows the overlay.
//!
//! shortcut: the keys work on every screen, the play included; lazer ignores `ToggleMute`, `NextVolumeMeter` and `PreviousVolumeMeter` until the
//! intro screen has loaded (`introScreen == null`), here they work from the start.

use crate::settings;
use osu_lazer::song_select::host::{scaling_content, set_scaling, HostSample};
use osu_lazer::volume::{MeterKind, VolumeAction, VolumeEvent, VolumeGlyphs, VolumeOverlay};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::Instant;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

pub struct LazerVolume {
    tree: Tree,
    input: InputManager,
    overlay: VolumeOverlay,
    emitter: Emitter,
    size: Vec2,
    started: Instant,
    inputs: Vec<Input>,
    samples: Rc<RefCell<Vec<HostSample>>>,
    bank: crate::lazer_select::SampleBank,
    seen_generation: u64,
}

fn values(s: &settings::Settings) -> [f64; 4] {
    [f64::from(s.master), f64::from(s.music), f64::from(s.sample), f64::from(s.hitsound)]
}

impl LazerVolume {
    fn new(fonts: FontStore, assets: &Path, size: [f32; 2]) -> LazerVolume {
        let size = v2(size[0], size[1]);
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let mut input = InputManager::new();
        let samples: Rc<RefCell<Vec<HostSample>>> = Rc::default();
        {
            let samples = samples.clone();
            input.set_sink(move |t| {
                if t.kind == "sample" {
                    let get = |k: &str| t.details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse::<f64>().ok());
                    samples.borrow_mut().push(HostSample { name: t.event.clone(), frequency: get("frequency").unwrap_or(1.0), volume: get("volume").unwrap_or(1.0), balance: get("balance").unwrap_or(0.0) });
                }
            });
        }
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        set_scaling(&mut tree, content, size);
        let started = Instant::now();
        let overlay = VolumeOverlay::new(&mut tree, &mut input, content, VolumeGlyphs::load(assets), values(&settings::current()), 0.0);
        LazerVolume {
            tree,
            input,
            overlay,
            emitter: Emitter::new(),
            size,
            started,
            inputs: Vec::new(),
            samples,
            bank: crate::lazer_select::SampleBank::new(Some(assets.to_path_buf())),
            seen_generation: settings::generation(),
        }
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    fn resize(&mut self, w: f32, h: f32) {
        let size = v2(w, h);
        if size == self.size {
            return;
        }
        self.size = size;
        let root = self.tree.root();
        self.tree.set_size(root, size);
        // root > SizeableAlwaysInputContainer > ScalingDrawSizePreservingFillContainer > Container (see `scaling_content`)
        let mut n = root;
        for _ in 0..3 {
            n = self.tree.node(n).children[0];
        }
        set_scaling(&mut self.tree, n, size);
    }

    /// The cursor left the window: hover clears (framework: `UserInputManager.HandleHoverEvents` with `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.inputs.push(Input::CursorLeft);
    }

    /// The hidden overlay receives no cursor events. Resume at the hub's current position
    /// so a stale hover (including the input manager's initial origin) can't keep it open.
    fn seed_pointer(&mut self, [x, y]: [f32; 2]) {
        if !self.overlay.is_visible() {
            self.inputs.push(if x < 0.0 || y < 0.0 { Input::CursorLeft } else { Input::MouseMove(v2(x, y)) });
        }
    }

    /// One frame: the settings the panel changed, the pointer, the clock, and what the meters changed.
    fn frame(&mut self, pointer: [f32; 2], t: f64) {
        self.tree.set_clock_time(ClockId(0), t);
        let g = settings::generation();
        if g != self.seen_generation {
            self.seen_generation = g;
            self.seed_pointer(pointer);
            self.overlay.set_values(values(&settings::current()), t);
        }
        let inputs = std::mem::take(&mut self.inputs);
        self.input.update(&mut self.tree, t, &inputs);
        self.overlay.update(&mut self.tree, &mut self.input, t);
        self.tree.update();
        for e in self.overlay.take_events() {
            match e {
                VolumeEvent::Value(kind, v) => {
                    let v = v as f32;
                    // `Bindable.Value` of the setting: the settings are written when the overlay hides
                    settings::update_live(|s| match kind {
                        MeterKind::Master => s.master = v,
                        MeterKind::Music => s.music = v,
                        MeterKind::Effect => s.sample = v,
                        MeterKind::Hitsound => s.hitsound = v,
                    });
                    // the meters are the source of this change
                    self.seen_generation = settings::generation();
                }
                VolumeEvent::Muted(m) => crate::track_fx::set_muted(m),
                VolumeEvent::Sample(p) => self.samples.borrow_mut().push(HostSample { name: p.name, frequency: p.frequency, volume: p.volume, balance: p.balance }),
                VolumeEvent::Hidden => settings::save_now(),
            }
        }
    }

    fn present(&self) -> bool {
        self.overlay.is_present(&self.tree)
    }

    fn draw(&mut self, scene: &mut Scene) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }
}

fn ensure(size: [f32; 2]) -> bool {
    if crate::hub::with(|h| h.lazer_volume.is_some()) {
        return true;
    }
    let Some(assets) = crate::skin::asset_dir() else {
        return false;
    };
    let fonts = match crate::lazer_select::read_fonts(&assets) {
        Ok(f) => f,
        Err(e) => {
            crate::diag_warn!("lazer volume overlay unavailable: {e}");
            return false;
        }
    };
    let built = LazerVolume::new(fonts, &assets, size);
    crate::hub::with(|h| h.lazer_volume = Some(built));
    true
}

/// `OsuGame`'s `volume.Adjust(action, amount, isPrecise)` (and `ScrollAdjustsVolume`): builds the overlay the first time. `false`: it is
/// unavailable (no assets) and the caller keeps the change.
pub fn adjust(action: VolumeAction, amount: f32, precise: bool, window: [f32; 2]) -> bool {
    if !ensure(window) {
        return false;
    }
    crate::hub::with(|h| {
        let pointer = h.seen_pointer();
        let Some(v) = h.lazer_volume.as_mut() else { return false };
        v.seed_pointer(pointer);
        let now = v.now();
        v.overlay.adjust(action, f64::from(amount), precise, now)
    })
}

/// The window's size, for building the overlay the first time (the hub has no window; the pointer's window is the one that paints).
fn window_size() -> [f32; 2] {
    crate::hub::with(|h| h.window_size)
}

/// Draws the overlay over `scene` (after the toolbar). A frame costs nothing while it is not built, and little while it is hidden.
pub fn paint(scene: &mut Scene, window: (u32, u32)) {
    crate::hub::with(|h| {
        h.window_size = [window.0 as f32, window.1 as f32];
        let pointer = h.seen_pointer();
        let Some(v) = h.lazer_volume.as_mut() else { return };
        v.resize(window.0 as f32, window.1 as f32);
        v.frame(pointer, v.now());
        if v.present() {
            v.draw(scene);
        }
    });
}

/// Whether a mouse press at `pointer` (window pixels, the space `route` reads the hub pointer in) lands over
/// the shown volume overlay: such a press is the overlay's (a meter drag), so the raw input thread's copy of
/// it must not also reach the play's judge. Releases are never gated here: a release always passes on, as in
/// `route`.
pub fn press_over_present(pointer: [f32; 2]) -> bool {
    crate::hub::with(|h| {
        h.lazer_volume
            .as_mut()
            .is_some_and(|v| v.present() && v.overlay.contains(&v.tree, v2(pointer[0], pointer[1])))
    })
}

/// The window's events: Alt+scroll and the volume keys adjust; while the overlay shows, a press or scroll over it is its own and the pointer
/// moves reach it. Returns true when the event is used up.
pub fn route(event: &WindowEvent, mods: ModifiersState) -> bool {
    match event {
        WindowEvent::MouseWheel { delta, .. } => {
            let (delta, precise) = crate::scroll_input::from_winit(delta);
            let n = delta.y;
            if n == 0.0 {
                return false;
            }
            // lazer: a scroll over a shown overlay is the meter's (it is hovered and handles `OnScroll`)
            let over = crate::hub::with(|h| {
                let p = h.seen_pointer();
                h.lazer_volume.as_mut().is_some_and(|v| {
                    let over = v.overlay.contains(&v.tree, v2(p[0], p[1]));
                    if over {
                        v.inputs.push(Input::Scroll { delta, precise });
                    }
                    over
                })
            });
            if over {
                return true;
            }
            // `ScrollAdjustsVolume(requireAltPressed: true)`
            if crate::scroll_input::alt_volume(mods) {
                return adjust(VolumeAction::IncreaseVolume, n, precise, window_size());
            }
            false
        }
        WindowEvent::KeyboardInput { event: ke, .. } => {
            if ke.state != ElementState::Pressed {
                return false;
            }
            let PhysicalKey::Code(code) = ke.physical_key else { return false };
            let action = if mods.alt_key() && !mods.control_key() {
                match code {
                    KeyCode::ArrowUp => Some(VolumeAction::IncreaseVolume),
                    KeyCode::ArrowDown => Some(VolumeAction::DecreaseVolume),
                    KeyCode::ArrowLeft => Some(VolumeAction::PreviousVolumeMeter),
                    KeyCode::ArrowRight => Some(VolumeAction::NextVolumeMeter),
                    _ => None,
                }
            } else if mods.control_key() && !mods.alt_key() && code == KeyCode::F4 {
                Some(VolumeAction::ToggleMute)
            } else {
                None
            };
            let Some(action) = action else { return false };
            // "All actions below this point don't allow key repeat": only the two volume actions repeat
            if ke.repeat && !matches!(action, VolumeAction::IncreaseVolume | VolumeAction::DecreaseVolume) {
                return false;
            }
            adjust(action, 1.0, false, window_size())
        }
        WindowEvent::CursorMoved { position, .. } => {
            crate::hub::with(|h| {
                if let Some(v) = h.lazer_volume.as_mut().filter(|v| v.present()) {
                    v.inputs.push(Input::MouseMove(v2(position.x as f32, position.y as f32)));
                }
            });
            false
        }
        WindowEvent::CursorLeft { .. } => {
            crate::hub::with(|h| {
                if let Some(v) = h.lazer_volume.as_mut().filter(|v| v.present()) {
                    v.mouse_leave();
                }
            });
            false
        }
        WindowEvent::MouseInput { state, button, .. } => {
            let Some(b) = crate::input_modes::ui_button(*button) else { return false };
            let down = *state == ElementState::Pressed;
            crate::hub::with(|h| {
                let p = h.seen_pointer();
                let Some(v) = h.lazer_volume.as_mut().filter(|v| v.present()) else { return false };
                // a release is always passed on (a press that began on the overlay ends on it); only presses over it are used up
                let over = v.overlay.contains(&v.tree, v2(p[0], p[1]));
                if down && !over {
                    return false;
                }
                // the button lands where the pointer is, whether or not a move reached the tree first
                v.inputs.push(Input::MouseMove(v2(p[0], p[1])));
                v.inputs.push(Input::MouseButton(b, down));
                over
            })
        }
        _ => false,
    }
}

/// The overlay's sounds (the hover of a selected meter, the tick), from the frame that reads audio.
pub fn play_samples(engine: &osu_audio::AudioEngine) {
    crate::hub::with(|h| {
        if let Some(v) = h.lazer_volume.as_mut() {
            let pending = std::mem::take(&mut *v.samples.borrow_mut());
            for s in &pending {
                v.bank.play(engine, s);
            }
        }
    });
}

/// The inputs waiting for the overlay's next update (tests read what a route fed the tree).
#[cfg(test)]
pub fn test_pending_inputs() -> Vec<Input> {
    crate::hub::with(|h| h.lazer_volume.as_ref().map(|v| v.inputs.clone()).unwrap_or_default())
}

/// Step the real tree without charging the first font rasterisation to the pop-out clock.
#[cfg(test)]
pub(crate) fn test_frames(times: &[u32]) -> bool {
    crate::hub::with(|h| {
        let pointer = h.seen_pointer();
        let v = h.lazer_volume.as_mut().unwrap();
        let start = v.now();
        for &time in times {
            v.frame(pointer, start + f64::from(time));
        }
        v.overlay.is_visible()
    })
}

#[test]
fn opening_without_a_fresh_mouse_move_uses_the_drawn_pointer_and_times_out() {
    let parking = [1700.0, 100.0]; // OverlaysVolumeCommand.step
    crate::hub::with(|h| {
        h.pointer = [0.0, 0.0];
        h.drawn_pointer = Some(parking);
    });
    assert!(adjust(VolumeAction::IncreaseVolume, 1.0, false, [1920.0, 1080.0]));
    assert!(matches!(test_pending_inputs().first(), Some(Input::MouseMove(p)) if *p == v2(parking[0], parking[1])));
    assert!(!test_frames(&[0, 100, 200, 1100]));
}
