//! The screens of the game and how they follow each other: the song menu, then a play, then the menu again.
//!
//! This module is the state machine and has no window. `menu_screen` shows the menu in a window and `app::run_on`
//! plays a map; `run` below chains them.

use crate::app::{self, PlayEnd};
use crate::args::Args;
use crate::loader;
use crate::menu_screen::{self, MenuExit};
use osu_core::Mods;
use osu_library::{DifficultyRef, Library};
use osu_menu::{Action, Event, Menu, PlayOptions, PlayRequest};
use std::rc::Rc;
use winit::event_loop::EventLoop;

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
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Launch {
    pub difficulty: DifficultyRef,
    pub mods: Mods,
    pub rate: f64,
}

/// Turns the menu's options into the app's mods: Easy, Hard Rock and Hidden, the AR/CS/OD/HP overrides, and the
/// speed as the play's rate. Command line mods in `base` stay (the menu only adds to them).
pub fn launch_of(req: &PlayRequest, base: &Mods) -> Launch {
    let o: &PlayOptions = &req.options;
    let mut mods = *base;
    mods.easy |= o.easy;
    mods.hard_rock |= o.hard_rock;
    mods.hidden |= o.hidden;
    mods.overrides.ar = o.ar.or(mods.overrides.ar);
    mods.overrides.cs = o.cs.or(mods.overrides.cs);
    mods.overrides.od = o.od.or(mods.overrides.od);
    mods.overrides.hp = o.hp.or(mods.overrides.hp);
    Launch { difficulty: req.difficulty, mods, rate: o.speed }
}

/// The menu and the screen on show.
pub struct Shell<'a> {
    pub menu: Menu<'a>,
    pub screen: Screen,
    base_mods: Mods,
    /// Selection changes since the screen last took them (for the music preview).
    pub changes: Vec<osu_menu::Selection>,
}

impl<'a> Shell<'a> {
    pub fn new(lib: &'a Library, base_mods: Mods) -> Self {
        Shell { menu: Menu::new(lib), screen: Screen::Menu, base_mods, changes: Vec::new() }
    }

    /// Feeds a menu event. Enter on a difficulty moves to the play screen; Esc with an empty search quits.
    pub fn handle(&mut self, ev: Event) -> Next {
        if self.screen != Screen::Menu {
            return Next::Nothing;
        }
        let actions = self.menu.handle(ev);
        self.take(actions)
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
                Action::Quit => return Next::Quit,
                Action::SelectionChanged(sel) => self.changes.push(sel),
            }
        }
        Next::Nothing
    }

    /// The play is over. The menu comes back with the same selection, search and options. Returns whether the
    /// program goes on: a closed window or `--exit-after` ends it.
    pub fn play_ended(&mut self, end: PlayEnd) -> bool {
        self.screen = Screen::Menu;
        matches!(end, PlayEnd::Esc | PlayEnd::Finished)
    }
}

/// Runs the menu and the plays it starts until the player quits.
pub fn run(args: Args) -> Result<(), String> {
    let lib = Rc::new(loader::open_library(&args)?);
    let mut el = EventLoop::new().map_err(|e| e.to_string())?;
    let mut shell = Shell::new(&lib, args.mods);
    let mut script = args.menu_script.clone();
    loop {
        match menu_screen::run(&mut el, &lib, &mut shell, &args, script.take())? {
            MenuExit::Quit => return Ok(()),
            MenuExit::Play(launch) => {
                let mut a = args.clone();
                a.mods = launch.mods;
                a.rate = Some(launch.rate);
                let loaded = match loader::load_difficulty(Rc::clone(&lib), launch.difficulty, &a, true) {
                    Ok(l) => l,
                    Err(e) => {
                        eprintln!("osu-app: {e}");
                        shell.screen = Screen::Menu;
                        continue;
                    }
                };
                let end = app::run_on(&mut el, a, loaded, true)?;
                if !shell.play_ended(end) {
                    return Ok(());
                }
            }
        }
    }
}
