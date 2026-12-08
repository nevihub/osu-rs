//! The main menu, ported from lazer's `Screens/Menu`: the button system around the logo, the logo itself, the side flashes and the
//! hold-to-exit overlay, on `osu-ui`.
//!
//! lazer: osu.Game/Screens/Menu/MainMenu.cs, ButtonSystem.cs, MainMenuButton.cs, OsuLogo.cs, MenuSideFlashes.cs
//!
//! `MainMenuScreen` is headless: the app feeds it a [`BeatSource`] (the menu music's beat) and the input through the `InputManager`, and
//! acts on the [`MainMenuEvent`]s it returns. `slice` runs it on a stepped clock in the oracle's dump shape.
//!
//! One frame, in this order (`slice::MainMenuSlice::step` is the reference):
//! 1. `screen.begin_frame(t)`: delayed tasks the frame's input schedules count from `t`;
//! 2. the input (`InputManager::update`); `screen.note_activity(t)` for the idle timer;
//! 3. `screen.update(tree, beat, reporter, mouse, t, dt)`;
//! 4. `Tree::update`; then `screen.update_after_children`, and one more `Tree::update` when it returns `true`;
//! 5. `screen.finish_frame`: the live properties lazer reads from the final layout (the button flow's origin, the logo's input flag);
//! 6. `screen.take_events()`: what the app acts on.
//!
//! The screen is entered with `screen.enter(tree, t)` (`LogoArriving` is scheduled on the logo, as lazer does, and runs in the logo's
//! first update; the oracle's frames before time 0 are `screen.preroll`).
//!
//! The intro (`intro`: `IntroTriangles`, checked by `intro_slice`) runs before the screen is entered; the logo's visualiser bars are drawn
//! (`OsuLogo::build_bars`, amplitudes checked against the oracle in `main_menu_slice`).
//!
//! Not ported (listed in the report): the song ticker, the tips and the online banner (its visibility is reported),
//! the supporter display, the seasonal lighting, `ConfirmExitDialog` (an event), the login overlay, the mobile disclaimer, the icon
//! shadow, `PresentBeatmap`, the toolbar.

pub mod background;
pub mod beat;
pub mod button;
pub mod button_system;
pub mod events;
pub mod intro;
pub mod intro_any;
pub mod intro_circles;
pub mod intro_slice;
pub mod intro_welcome;
pub mod logo;
pub mod misc;
pub mod screen;
pub mod slice;
pub mod ticker;
pub mod tips;

pub use beat::{Amplitudes, BeatSource, EffectPoint, TimingPoint};
pub use button::ButtonSystemState;
pub use button_system::MenuConfig;
pub use events::{load_fonts, Assets, MainMenuEvent, Outbox};
pub use logo::OsuLogo;
pub use screen::{MainMenuScreen, ScreenConfig};
