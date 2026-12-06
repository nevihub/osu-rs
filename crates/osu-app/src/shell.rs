//! The screens of the game and how they follow each other: the song menu, then a play, then the menu again.
//!
//! This module is the state machine and has no window. `game` keeps one window for the menu and the plays.

use crate::app::PlayEnd;
use crate::args::{Args, MAX_RATE, MIN_RATE};
use crate::loader;
use crate::notice::Notice;
use osu_core::Mods;
use osu_library::{DifficultyRef, Library};
use osu_menu::{Action, Event, Menu, PlayOptions, PlayRequest};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Menu,
    /// Playing this difficulty.
    Play(DifficultyRef),
}

/// What the shell wants done after an event.
#[derive(Clone, Debug, PartialEq)]
pub enum Next {
    Nothing,
    /// Start playing with these settings.
    Play(Launch),
    Quit,
}

/// What a play starts with.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    pub difficulty: DifficultyRef,
    pub mods: Mods,
    pub extras: crate::mod_extras::ModExtras,
    pub rate: f64,
    /// The Auto mod was picked: the game plays itself (watch mode).
    pub auto: bool,
    /// Watch this replay file (`.osr`) instead of playing: the mods and speed are the file's.
    pub replay: Option<std::path::PathBuf>,
}

/// Turns the menu's options into the app's mods: Easy, Hard Rock and Hidden, the AR/CS/OD/HP overrides, and the
/// speed as the play's rate. Command line mods in `base` stay (the menu only adds to them).
pub fn launch_of(req: &PlayRequest, base: &Mods) -> Launch {
    let o: &PlayOptions = &req.options;
    let mut mods = *base;
    mods.easy |= o.easy;
    if o.easy {
        mods.easy_retries = o.easy_retries;
    }
    mods.hard_rock |= o.hard_rock;
    mods.hidden |= o.hidden;
    mods.overrides.ar = o.ar.or(mods.overrides.ar);
    mods.overrides.cs = o.cs.or(mods.overrides.cs);
    mods.overrides.od = o.od.or(mods.overrides.od);
    mods.overrides.hp = o.hp.or(mods.overrides.hp);
    // the Classic mod from the menu (a `--mods CL` on the command line stays, and the menu's settings win over its defaults)
    if let Some(c) = o.classic {
        mods.classic = Some(osu_core::ClassicMod {
            no_slider_head_accuracy: c.no_slider_head_accuracy,
            classic_note_lock: c.classic_note_lock,
            always_play_tail_sample: c.always_play_tail_sample,
            fade_hit_circle_early: c.fade_hit_circle_early,
            classic_health: c.classic_health,
        });
    }
    // lazer: Mirror, Random and Target Practice (a seed left empty is drawn now: `Seed.Value ??= RNG.Next()`; it then stays for the retries)
    let mm = &o.map_mods;
    if let Some(r) = mm.mirror {
        use osu_core::{MirrorMod, MirrorType};
        mods.mirror = Some(MirrorMod { reflection: match r { 1 => MirrorType::Vertical, 2 => MirrorType::Both, _ => MirrorType::Horizontal } });
    }
    if let Some(r) = mm.random {
        mods.random = Some(osu_core::RandomMod { seed: r.seed.unwrap_or_else(osu_core::fresh_seed), angle_sharpness: r.angle_sharpness });
    }
    if let Some(t) = mm.target_practice {
        mods.target_practice = Some(osu_core::TargetPracticeMod { seed: t.seed.unwrap_or_else(osu_core::fresh_seed), metronome: t.metronome });
    }
    // the input, assist and judging mods from the menu (the command line's stay)
    let a = &o.assist;
    mods.assist.relax |= a.relax;
    mods.assist.autopilot |= a.autopilot;
    mods.assist.spun_out |= a.spun_out;
    mods.assist.strict_tracking |= a.strict_tracking;
    if a.alternate {
        mods.assist.input_block = Some(osu_core::InputBlock::Alternate);
    }
    if a.single_tap {
        mods.assist.input_block = Some(osu_core::InputBlock::SingleTap);
    }
    if let Some(c) = a.accuracy_challenge {
        mods.assist.accuracy_challenge = Some(osu_core::AccuracyChallenge {
            minimum_accuracy: c.minimum_accuracy,
            mode: if c.maximum_achievable { osu_core::AccuracyMode::MaximumAchievable } else { osu_core::AccuracyMode::Standard },
            restart: c.restart,
        });
    }
    // One source of truth for the speed: `mods.rate`. The menu's speed, when it is not 1, is the play's speed; at 1
    // the command line's `--rate`, DT or HT stays. The score multiplier reads `mods.rate`, so what is played, scored
    // and labelled is one number.
    if (o.speed - 1.0).abs() > 1e-9 && o.speed.is_finite() {
        mods.rate = o.speed.clamp(MIN_RATE, MAX_RATE);
    }
    Launch { difficulty: req.difficulty, mods, extras: crate::mod_extras::ModExtras::from_options(o), rate: mods.rate, auto: o.auto || o.cinema, replay: None }
}

/// The menu and the screen on show.
pub struct Shell<'a> {
    pub menu: Menu<'a>,
    pub screen: Screen,
    base_mods: Mods,
    /// Selection changes since the screen last took them (for the music preview).
    pub changes: Vec<osu_menu::Selection>,
    /// A message for the player (a play that could not start), drawn over the menu for a few seconds.
    pub notice: Option<Notice>,
}

impl<'a> Shell<'a> {
    pub fn new(lib: &'a Library, base_mods: Mods) -> Self {
        Shell { menu: Menu::new(lib), screen: Screen::Menu, base_mods, changes: Vec::new(), notice: None }
    }

    /// A play could not start or went wrong: the menu is on again and says why.
    pub fn play_failed(&mut self, message: impl Into<String>) {
        let message = message.into();
        crate::diag_warn!("osu-app: {message}");
        self.screen = Screen::Menu;
        self.notice = Some(Notice::new(message));
    }

    /// Feeds a menu event. Enter on a difficulty moves to the play screen; Esc with an empty search quits.
    pub fn handle(&mut self, ev: Event) -> Next {
        if self.screen != Screen::Menu {
            return Next::Nothing;
        }
        let actions = self.menu.handle(ev);
        self.take(actions)
    }

    /// A play was chosen on another screen (lazer's song select): the same start as the menu's Enter.
    pub fn play_request(&mut self, req: PlayRequest) -> Next {
        if self.screen != Screen::Menu {
            return Next::Nothing;
        }
        self.screen = Screen::Play(req.difficulty);
        Next::Play(launch_of(&req, &self.base_mods))
    }

    /// Frame tick of the menu.
    pub fn update(&mut self, dt: f32) -> Next {
        if self.screen != Screen::Menu {
            return Next::Nothing;
        }
        let actions = self.menu.update(dt);
        self.take(actions)
    }

    fn take(&mut self, actions: Vec<Action>) -> Next {
        for a in actions {
            match a {
                Action::Play(req) => {
                    self.screen = Screen::Play(req.difficulty);
                    return Next::Play(launch_of(&req, &self.base_mods));
                }
                // Escape (empty search) or the Back button. In osu! these lead back to the main menu, never out of
                // the game; this app has no main menu, so they stay here and say how to quit (Alt+F4 closes the
                // window, as in osu!).
                Action::Quit => self.notice = Some(Notice::new(back_notice(crate::settings::controls()))),
                Action::SelectionChanged(sel) => self.changes.push(sel),
            }
        }
        Next::Nothing
    }

    /// The play is over. The menu comes back with the same selection, search and options. Returns whether the
    /// program goes on: a closed window or `--exit-after` ends it.
    pub fn play_ended(&mut self, end: PlayEnd) -> bool {
        self.screen = Screen::Menu;
        matches!(end, PlayEnd::Esc | PlayEnd::Finished | PlayEnd::Results | PlayEnd::Retry)
    }
}

/// What Esc with an empty search says in song select.
/// Stable: Esc leads back to the main menu; lazer: `GlobalAction.Back` does (`FocusedTextBox.OnPressed` clears a
/// non-empty search first, which the menu does under both choices).
/// shortcut: this app has no main menu, so both choices show the same line; upgrade when osu-lazer's main menu is
/// wired and Back can leave song select for it.
// lazer: SongSelect.OnExiting / OsuScreen back handling (GlobalAction.Back)
pub fn back_notice(controls: crate::settings::Controls) -> &'static str {
    match controls {
        crate::settings::Controls::Stable | crate::settings::Controls::Lazer => "Alt+F4 to quit",
    }
}

/// Runs the menu and the plays it starts, in one window, until the player quits.
pub fn run(args: Args) -> Result<(), String> {
    // The library (the index of ~82k difficulties) opens on a helper thread while this one opens the sound device.
    let opening = {
        let args = args.clone();
        std::thread::Builder::new().name("library-open".into()).spawn(move || loader::open_library(&args)).map_err(|e| e.to_string())?
    };
    let prep = crate::game::prepare_run(&args);
    let lib = std::sync::Arc::new(opening.join().map_err(|_| "the library thread stopped".to_string())??);
    println!("startup: library open at {:.0} ms", crate::hub::since_start_ms());
    loader::refresh_stable_in_background(&args);
    let mut shell = Shell::new(&lib, args.mods);
    crate::game::run_menu(&lib, &mut shell, &args, prep)
}

#[cfg(test)]
mod tests {
    use super::back_notice;
    use crate::settings::Controls;

    #[test]
    fn esc_in_song_select_says_the_same_under_stable_as_before() {
        assert_eq!(back_notice(Controls::Stable), "Alt+F4 to quit");
        assert_eq!(back_notice(Controls::Lazer), "Alt+F4 to quit");
    }
}
