//! The screen flow: which screen is showing, and every move from one screen to the next.
//!
//! One owner for what used to be kept in step by hand (the shell's screen, the menu window's lazer screen, the menu exit and
//! the play hand-off). It has no window, no sound and no GPU: it decides, and says what the window owner must build in a
//! [`Build`]. A call that does not fit the screen on show is [`Refused`], so a stale or misplaced call cannot start a play.
//!
//! The screens follow lazer's: intro, main menu, song select, player loader, player, results screen.
//!
//! Quick retry (holding the retry key during a play, `App::restart`) is not a transition: the play stays the screen.
//!
//! Speed: no per-frame work. A transition is a few moves of a small enum; the only thing that runs per frame is
//! [`StableMenu::update`], which forwards the stable list's own tick.

use crate::app::PlayEnd;
use crate::args::{MAX_RATE, MIN_RATE};
use crate::notice::Notice;
use osu_core::Mods;
use osu_library::{DifficultyRef, Library};
use osu_menu::{Action, Event, Menu, PlayOptions, PlayRequest};
use std::sync::Arc;

/// The screen on show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The game is starting: no screen is built yet (the stable list answers keys meanwhile).
    Intro,
    MainMenu,
    SongSelect,
    /// lazer's `PlayerLoader`.
    Loader,
    /// A play is running (or being handed the window).
    Player,
    /// lazer's `ResultsScreen`.
    Results,
}

/// What the window owner builds or does after a transition.
#[derive(Debug, PartialEq)]
#[must_use = "the window owner has to build what the flow asks for"]
pub enum Build {
    Nothing,
    /// The program ends.
    Quit,
    /// Show the player loader for this ticket. If it cannot be built, hand the ticket to [`ScreenFlow::loader_unavailable`].
    Loader(Loading),
    /// Load the play's map now and wait: the loader pushes it later ([`ScreenFlow::loader_ready`]).
    Load(Launch),
    /// Load the play's map and attach it to the window at once (no loader).
    PlayNow(Launch),
    /// The loader pushed the play: the window goes to the play that was loaded.
    Start,
    /// The loader was left by Back: drop the loaded play and show song select again.
    Cancel,
    /// The menus come back (song select).
    Menu,
    /// The stable look's main menu is showing (Esc from song select, or the run's first screen). The menu owner
    /// already drew it; the window owner only has to accept it.
    MainMenu,
    /// Show lazer's results screen for this play (a score from the play, or an older one of the map).
    Results(Launch),
    /// The running play pauses through its own pause path.
    Pause,
}

/// A call that does not fit the screen on show (or a ticket of an older loader).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Refused {
    pub call: &'static str,
    pub screen: Screen,
}

/// The loader's ticket. Only the flow makes one, it cannot be copied, and every loader call needs the one of the loader on show,
/// so a loader that was left cannot start a play.
#[derive(Debug, PartialEq)]
pub struct Loading {
    id: u64,
    launch: Box<Launch>,
}

impl Loading {
    /// What the loader is for.
    pub fn launch(&self) -> &Launch {
        &self.launch
    }
}

/// How a play ended, as plain data (the score itself stays with the window owner).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PlayEnded {
    pub end: PlayEnd,
    /// The play left a score for the results screen.
    pub results: bool,
    /// Why the play went wrong, if it did.
    pub failure: Option<String>,
}

#[derive(Debug)]
enum State {
    Intro,
    MainMenu,
    SongSelect,
    Loader { launch: Launch, id: u64 },
    Player(Launch),
    /// The one map named on the command line: no menus, no loader, no results.
    Standalone,
    Results(Launch),
}

/// The owner of which screen is showing.
pub struct ScreenFlow {
    state: State,
    next_ticket: u64,
    retries: u32,
    /// An overlay (the options panel, lazer's settings or the beatmap listing) is up. Not a screen.
    overlay: bool,
    /// A message for the player (a play that could not start), drawn over the menu for a few seconds.
    pub notice: Option<Notice>,
    /// The stable look's main menu is the one under song select (so Esc there goes back to it, as in stable).
    stable_main: bool,
    base_mods: Mods,
}

impl ScreenFlow {
    pub fn new(base_mods: Mods) -> Self {
        ScreenFlow { state: State::Intro, next_ticket: 0, retries: 0, overlay: false, notice: None, stable_main: false, base_mods }
    }

    /// The flow of a run that plays one map and has no menus.
    pub fn standalone() -> Self {
        ScreenFlow { state: State::Standalone, ..ScreenFlow::new(Mods::none()) }
    }

    pub fn screen(&self) -> Screen {
        match self.state {
            State::Intro => Screen::Intro,
            State::MainMenu => Screen::MainMenu,
            State::SongSelect => Screen::SongSelect,
            State::Loader { .. } => Screen::Loader,
            State::Player(_) | State::Standalone => Screen::Player,
            State::Results(_) => Screen::Results,
        }
    }

    /// What the loader, the play or the results are for.
    pub fn launch(&self) -> Option<&Launch> {
        match &self.state {
            State::Loader { launch, .. } | State::Player(launch) | State::Results(launch) => Some(launch),
            _ => None,
        }
    }

    /// Whether an overlay (options, settings, beatmap listing) is up.
    pub fn options_open(&self) -> bool {
        self.overlay
    }

    /// Whether the stable song list takes keys and ticks now: any screen but the loader and the play.
    fn list_live(&self) -> bool {
        !matches!(self.state, State::Loader { .. } | State::Player(_) | State::Standalone)
    }

    fn refuse(&self, call: &'static str) -> Refused {
        Refused { call, screen: self.screen() }
    }

    pub(crate) fn retries(&self) -> u32 {
        self.retries
    }

    fn ticket(&mut self, launch: Launch, retry: bool) -> Loading {
        self.retries = if retry { self.retries.saturating_add(1) } else { 0 };
        self.next_ticket += 1;
        let id = self.next_ticket;
        self.state = State::Loader { launch: launch.clone(), id };
        Loading { id, launch: Box::new(launch) }
    }

    // ---- screens that need no building ----

    /// Whether the stable look's main menu is the one under song select.
    pub fn stable_main(&self) -> bool {
        self.stable_main
    }

    /// Notes (or clears) that the stable look's main menu is under the current screen, without moving to it:
    /// switching the presentation to Stable mid-session (from song select) makes Esc's way back exist while the
    /// player stays where they are; switching back to Lazer clears it so nothing stable stays in charge.
    pub fn set_stable_main(&mut self, on: bool) {
        self.stable_main = on;
    }

    /// The stable look's main menu was built: the game opens on it (its cookie, then the bars).
    pub fn stable_main_ready(&mut self) -> Result<(), Refused> {
        match self.state {
            // `MainMenu`: the look was switched to stable while a main menu showed; the stable one takes over.
            State::Intro | State::SongSelect | State::MainMenu => {
                self.state = State::MainMenu;
                self.stable_main = true;
                Ok(())
            }
            _ => Err(self.refuse("stable_main_ready")),
        }
    }

    /// The stable song list is the song select (lazer presentation, or lazer's screens failed to build).
    pub fn song_select_ready(&mut self) -> Result<(), Refused> {
        match self.state {
            State::Intro => {
                self.state = State::SongSelect;
                Ok(())
            }
            _ => Err(self.refuse("song_select_ready")),
        }
    }

    /// lazer's main menu was built: the game opens on it (also when the look is switched to lazer later).
    pub fn main_menu_ready(&mut self) -> Result<(), Refused> {
        match self.state {
            // `Results`: the menu was attached after a play ended and built the main menu there (the look was switched to lazer
            // during the play); the results screen then cannot be built and the main menu stays.
            // `MainMenu`: the look was switched to lazer while the stable main menu showed; lazer's takes its place.
            State::Intro | State::SongSelect | State::Results(_) | State::MainMenu => {
                self.state = State::MainMenu;
                self.stable_main = false;
                Ok(())
            }
            _ => Err(self.refuse("main_menu_ready")),
        }
    }

    /// Solo pushes song select while the main menu suspends (`MainMenu.loadSongSelect`).
    pub fn enter_song_select(&mut self) -> Result<(), Refused> {
        match self.state {
            State::MainMenu => {
                self.state = State::SongSelect;
                Ok(())
            }
            _ => Err(self.refuse("enter_song_select")),
        }
    }

    /// Back (`GlobalAction.Back`): the results screen to song select, song select to the main menu.
    pub fn back(&mut self) -> Result<(), Refused> {
        match self.state {
            State::Results(_) => {
                self.state = State::SongSelect;
                Ok(())
            }
            State::SongSelect => {
                self.state = State::MainMenu;
                Ok(())
            }
            _ => Err(self.refuse("back")),
        }
    }

    /// The toolbar's home button (`OsuGame.Home`): the main menu from song select or the results screen.
    pub fn home(&mut self) -> Result<(), Refused> {
        match self.state {
            State::SongSelect | State::Results(_) => {
                self.state = State::MainMenu;
                Ok(())
            }
            _ => Err(self.refuse("home")),
        }
    }

    // ---- plays ----

    /// A play was picked on song select (or the stable list): the loader comes first.
    // lazer: SongSelect.startRequested / OsuGame.PresentBeatmap -> PlayerLoader (Screens/Select/SongSelect.cs, Screens/Play/PlayerLoader.cs)
    pub fn play(&mut self, req: &PlayRequest) -> Result<Build, Refused> {
        if !self.list_live() {
            return Err(self.refuse("play"));
        }
        let launch = launch_of(req, &self.base_mods);
        Ok(Build::Loader(self.ticket(launch, false)))
    }

    /// A replay is watched, through the loader: the saved replay of a score on the results
    /// screen, or a `.osr` file the folder watcher found while a menu is up (the same ticket,
    /// so the loader shows either way).
    // lazer: OsuGame.PresentScore (ScorePresentType.Gameplay) -> ReplayPlayerLoader
    pub fn watch_replay(&mut self, launch: Launch) -> Result<Build, Refused> {
        if !self.list_live() {
            return Err(self.refuse("watch_replay"));
        }
        Ok(Build::Loader(self.ticket(launch, false)))
    }

    /// An older score of the map was clicked on song select: its results screen shows.
    // lazer: SongSelect score click -> OsuGame.PresentScore (ScorePresentType.Results)
    pub fn show_score(&mut self, launch: Launch) -> Result<Build, Refused> {
        if !matches!(self.state, State::SongSelect) {
            return Err(self.refuse("show_score"));
        }
        self.state = State::Results(launch.clone());
        Ok(Build::Results(launch))
    }

    /// The results screen could not be built: song select stays.
    pub fn results_unavailable(&mut self) -> Result<(), Refused> {
        match self.state {
            State::Results(_) => {
                self.state = State::SongSelect;
                Ok(())
            }
            _ => Err(self.refuse("results_unavailable")),
        }
    }

    /// Retry on the results screen: the same map again through the loader. `quick_restart` is the results hotkey
    /// retry (`Player.Restart(true)`); the Retry button is a normal restart (`Player.Restart()`).
    // lazer: ResultsScreen.OnRetry -> Player.Restart (Screens/Ranking/ResultsScreen.cs, Screens/Ranking/RetryButton.cs)
    pub fn retry(&mut self, quick_restart: bool) -> Result<Build, Refused> {
        let State::Results(launch) = &self.state else { return Err(self.refuse("retry")) };
        let mut launch = launch.clone();
        launch.quick_restart = quick_restart;
        Ok(Build::Loader(self.ticket(launch, true)))
    }

    /// A miss on the played score starts a live section with its exact difficulty and mods.
    pub fn practise_miss(&mut self, range: (f64, f64), setup: Option<(Mods, crate::mod_extras::ModExtras)>) -> Result<Build, Refused> {
        if crate::edition::pure() {
            return Err(self.refuse("practise_miss"));
        }
        let State::Results(launch) = &self.state else { return Err(self.refuse("practise_miss")) };
        let mut launch = launch.clone();
        launch.auto = false;
        launch.replay = None;
        launch.quick_restart = false;
        if let Some((mods, extras)) = setup {
            launch.mods = mods;
            launch.extras = extras;
            launch.rate = mods.rate;
        }
        launch.practice = Some(range);
        Ok(Build::Loader(self.ticket(launch, false)))
    }

    /// The loader could not be built (no GPU resources, no assets): the play starts straight away.
    pub fn loader_unavailable(&mut self, loading: Loading) -> Result<Build, Refused> {
        self.check(&loading, "loader_unavailable")?;
        self.state = State::Player((*loading.launch).clone());
        Ok(Build::PlayNow(*loading.launch))
    }

    /// The loader asks for the play to be loaded now.
    // lazer: PlayerLoader.prepareNewPlayer (Screens/Play/PlayerLoader.cs)
    pub fn loader_prepare(&mut self, loading: &Loading) -> Result<Build, Refused> {
        self.check(loading, "loader_prepare")?;
        Ok(Build::Load((*loading.launch).clone()))
    }

    /// The loader pushed the play.
    // lazer: PlayerLoader.contentIn / scheduleLoad -> this.Push(player)
    pub fn loader_ready(&mut self, loading: Loading) -> Result<Build, Refused> {
        self.check(&loading, "loader_ready")?;
        self.state = State::Player(*loading.launch);
        Ok(Build::Start)
    }

    /// The loader was left by Back.
    // lazer: PlayerLoader.OnExiting
    pub fn loader_back(&mut self, loading: Loading) -> Result<Build, Refused> {
        self.check(&loading, "loader_back")?;
        self.state = State::SongSelect;
        Ok(Build::Cancel)
    }

    fn check(&self, loading: &Loading, call: &'static str) -> Result<(), Refused> {
        match &self.state {
            State::Loader { id, .. } if *id == loading.id => Ok(()),
            _ => Err(self.refuse(call)),
        }
    }

    /// The play is over.
    // lazer: Player.Exit / Player.Restart / Player.progressToResults (Screens/Play/Player.cs)
    pub fn play_ended(&mut self, ended: PlayEnded) -> Result<Build, Refused> {
        let launch = match &self.state {
            State::Player(l) => Some(l.clone()),
            State::Standalone => None,
            _ => return Err(self.refuse("play_ended")),
        };
        // a closed window or `--exit-after` ends the program
        if !matches!(ended.end, PlayEnd::Esc | PlayEnd::Finished | PlayEnd::Results | PlayEnd::Retry | PlayEnd::QuickRetry) {
            return Ok(Build::Quit);
        }
        let Some(launch) = launch else { return Ok(Build::Quit) };
        if let Some(message) = ended.failure {
            self.set_notice(message);
        }
        if matches!(ended.end, PlayEnd::Retry | PlayEnd::QuickRetry) {
            // lazer: Player.cs Player.Restart. Only the current request determines whether to skip the intro.
            let mut launch = launch;
            launch.quick_restart = ended.end == PlayEnd::QuickRetry;
            return Ok(Build::Loader(self.ticket(launch, true)));
        }
        if ended.results {
            self.state = State::Results(launch.clone());
            return Ok(Build::Results(launch));
        }
        self.state = State::SongSelect;
        Ok(Build::Menu)
    }

    /// A play could not start or went wrong: song select is on again and says why.
    pub fn play_failed(&mut self, message: impl Into<String>) -> Build {
        self.set_notice(message.into());
        self.state = State::SongSelect;
        Build::Menu
    }

    /// A message over the screen that stays on show (a replay that cannot be played).
    pub fn tell(&mut self, message: impl Into<String>) {
        self.set_notice(message.into());
    }

    fn set_notice(&mut self, message: String) {
        crate::diag_warn!("osu-app: {message}");
        self.notice = Some(Notice::new(message));
    }

    /// The program ends (the main menu's Exit, a closed window).
    pub fn quit(&self) -> Build {
        Build::Quit
    }

    // ---- overlays ----

    /// An overlay opened (every opening counts, whatever else is open). A running play pauses through its real pause path.
    pub fn open_options(&mut self) -> Build {
        self.overlay = true;
        if self.screen() == Screen::Player { Build::Pause } else { Build::Nothing }
    }

    /// The last overlay closed. A paused play stays paused until the player resumes it.
    pub fn close_options(&mut self) -> Build {
        self.overlay = false;
        Build::Nothing
    }
}

/// The stable song list: its menu, and the selection changes the screen has not taken yet. It answers on every screen but the
/// loader and the play.
pub struct StableMenu {
    pub menu: Menu,
    /// Selection changes since the screen last took them (for the music preview).
    pub changes: Vec<osu_menu::Selection>,
    /// `own_collections::own_version` as of the collection list this menu shows, captured before that
    /// list was read: a change landing while it was read (stable's collections arriving, an edit,
    /// Maintenance's bulk delete) then still mismatches and the next tick re-reads the list, exactly
    /// as the lazer look's dropdown does (`LazerSelect::frame`).
    collections_seen_version: u64,
}

impl StableMenu {
    pub fn new(lib: Arc<Library>) -> Self {
        let seen = crate::own_collections::own_version();
        let menu = Menu::new_with_collections(Arc::clone(&lib), &crate::lazer_select::library_collections(&lib));
        StableMenu { menu, changes: Vec::new(), collections_seen_version: seen }
    }

    /// Like [`StableMenu::new`] with the menu model built ahead of time (see `Menu::new_prepared`).
    /// The prepared model may carry an older collection list (or only the library's own), so the
    /// merged list is laid over it here, capturing the version before reading it, as in [`StableMenu::new`].
    pub fn new_prepared(lib: Arc<Library>, prepared: osu_menu::PreparedModel) -> Self {
        let mut list = StableMenu { menu: Menu::new_prepared(lib, prepared), changes: Vec::new(), collections_seen_version: 0 };
        list.refresh_collections_now();
        list
    }

    /// Re-reads the merged collection list (lazer's with stable's merged in and osu-rs's own over
    /// them) and lays it over the menu, remembering the version captured before the read.
    pub(crate) fn refresh_collections_now(&mut self) {
        let seen = crate::own_collections::own_version();
        let collections = self.collections();
        self.menu.refresh_collections(&collections);
        self.collections_seen_version = seen;
    }

    /// Builds the list of a menu prepared without one, with the collections of now; true when it did.
    pub(crate) fn ensure_listed(&mut self) -> bool {
        let seen = crate::own_collections::own_version();
        let built = self.menu.ensure_listed(crate::lazer_select::library_collections);
        if built {
            self.collections_seen_version = seen;
        }
        built
    }

    /// The merged collection list changed behind this menu (stable's read landed, a collection was
    /// edited, Maintenance deleted files): re-read it, as the lazer look does.
    fn refresh_collections_if_changed(&mut self) {
        if crate::own_collections::own_version() != self.collections_seen_version {
            self.refresh_collections_now();
        }
    }

    /// Feeds a menu event. Enter on a difficulty asks for the loader; Esc with an empty search says how to quit.
    pub fn handle(&mut self, flow: &mut ScreenFlow, ev: Event) -> Build {
        if !flow.list_live() {
            return Build::Nothing;
        }
        self.refresh_collections_if_changed();
        let actions = self.menu.handle(ev);
        self.take(flow, actions)
    }

    /// Frame tick of the menu.
    pub fn update(&mut self, flow: &mut ScreenFlow, dt: f32) -> Build {
        if !flow.list_live() {
            return Build::Nothing;
        }
        self.refresh_collections_if_changed();
        let actions = self.menu.update(dt);
        self.take(flow, actions)
    }

    pub(super) fn collections(&self) -> Vec<osu_library::Collection> {
        crate::lazer_select::library_collections(self.menu.library())
    }

    fn map_md5(&self, d: DifficultyRef) -> Option<String> {
        let lib = self.menu.library();
        lib.difficulty(d).and_then(|(_, diff)| diff.md5.as_ref().map(ToString::to_string))
            .or_else(|| lib.read_osu(d).ok().map(|b| osu_core::golden::md5_hex(&b)))
    }

    fn take(&mut self, flow: &mut ScreenFlow, actions: Vec<Action>) -> Build {
        for a in actions {
            match a {
                Action::Play(req) => return flow.play(&req).unwrap_or(Build::Nothing),
                // Escape (empty search) or the Back button. In osu! these lead back to the main menu, never out of
                // the game: under the stable look the main menu is there, so they go to it. Only where there is no
                // main menu under the list (lazer's screens failed to build) do they stay and say how to quit
                // (Alt+F4 closes the window, as in osu!).
                Action::Quit => {
                    if flow.stable_main && flow.screen() == Screen::SongSelect {
                        return match flow.back() {
                            Ok(()) => Build::MainMenu,
                            Err(_) => Build::Nothing,
                        };
                    }
                    flow.notice = Some(Notice::new(back_notice(crate::settings::controls())));
                }
                Action::ManageCollections(d) => {
                    if let Some(md5) = self.map_md5(d) {
                        self.menu.manage_collections(md5, self.collections());
                    } else {
                        flow.notice = Some(Notice::new("Could not read the beatmap".to_owned()));
                    }
                }
                Action::SaveCollection(c) => {
                    use osu_lazer::song_select::{collections::CollectionChange, data::CollectionInfo};
                    let info = CollectionInfo { id: c.id, name: c.name, md5s: c.md5s };
                    match crate::own_collections::apply_change(CollectionChange::Toggled(info)) {
                        Ok(()) => self.refresh_collections_now(),
                        Err(e) => flow.notice = Some(Notice::new(format!("Could not save the collection: {e}"))),
                    }
                }
                Action::SelectionChanged(sel) => self.changes.push(sel),
            }
        }
        Build::Nothing
    }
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
    /// lazer: `PlayerLoader.QuickRestart` for this launch: the play auto-skips its intro. Only a results-screen
    /// hotkey retry sets it; a song-select pick and the menu Retry buttons leave it false.
    pub quick_restart: bool,
    /// Half-open section selected on Results, in map milliseconds.
    pub practice: Option<(f64, f64)>,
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
    Launch { difficulty: req.difficulty, mods, extras: crate::mod_extras::ModExtras::from_options(o), rate: mods.rate, auto: o.auto || o.cinema, replay: None, practice: None, quick_restart: false }
}

/// What Esc with an empty search says in song select when there is no main menu under it (lazer's screens failed
/// to build): the only way out is the window's own close.
/// Stable: Esc leads back to the main menu; lazer: `GlobalAction.Back` does (`FocusedTextBox.OnPressed` clears a
/// non-empty search first, which the menu does under both choices). Where a main menu exists, neither look shows
/// this line (see [`StableMenu::take`] and `MenuApp::back_to_main`).
// lazer: SongSelect.OnExiting / OsuScreen back handling (GlobalAction.Back)
pub fn back_notice(controls: crate::settings::Controls) -> &'static str {
    match controls {
        crate::settings::Controls::Stable | crate::settings::Controls::Lazer => "Alt+F4 to quit",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_library::SetId;

    fn launch(quick_restart: bool) -> Launch {
        Launch { difficulty: DifficultyRef { set: SetId(0), index: 0 }, mods: Mods::none(), extras: Default::default(), rate: 1.0, auto: false, replay: None, practice: None, quick_restart }
    }

    #[test]
    fn a_results_miss_opens_live_practice_with_the_played_mods_and_rate() {
        let mut flow = ScreenFlow::new(Mods::none());
        let mut play = launch(true);
        play.replay = Some("test.osr".into());
        play.rate = 1.25;
        play.mods.hidden = true;
        flow.state = State::Results(play);
        let Ok(Build::Loader(ticket)) = flow.practise_miss((550., 3550.), None) else { panic!("no loader") };
        let next = ticket.launch();
        assert!(next.mods.hidden && next.rate == 1.25);
        assert!(next.replay.is_none() && !next.auto && !next.quick_restart);
        assert_eq!(next.practice, Some((550., 3550.)));
    }

    // lazer: ResultsScreen's `HotkeyRetryOverlay` calls `player?.Restart(true)`, its Retry button `player.Restart()`.
    #[test]
    fn a_results_hotkey_retry_is_quick_and_the_retry_button_is_not() {
        let mut flow = ScreenFlow::new(Mods::none());
        flow.state = State::Results(launch(false));
        match flow.retry(true) {
            Ok(Build::Loader(loading)) => assert!(loading.launch().quick_restart, "the hotkey retry must reach the loader as a quick restart"),
            other => panic!("retry(true) from results: {other:?}"),
        }
        flow.state = State::Results(launch(true));
        match flow.retry(false) {
            Ok(Build::Loader(loading)) => assert!(!loading.launch().quick_restart, "the Retry button must not skip the next intro"),
            other => panic!("retry(false) from results: {other:?}"),
        }
    }

    #[test]
    fn a_hotkey_retry_counts_once_and_a_new_selection_clears_the_count() {
        let mut flow = ScreenFlow::new(Mods::none());
        for (i, end) in [PlayEnd::QuickRetry, PlayEnd::Retry].into_iter().enumerate() {
            flow.state = State::Player(launch(i != 0));
            let Ok(Build::Loader(loading)) = flow.play_ended(PlayEnded { end, results: false, failure: None }) else { panic!("missing loader") };
            assert_eq!(loading.launch().quick_restart, i == 0);
            assert_eq!(flow.retries(), i as u32 + 1);
        }
        flow.state = State::SongSelect;
        assert!(matches!(flow.watch_replay(launch(false)), Ok(Build::Loader(_))));
        assert_eq!(flow.retries(), 0);
    }

    // lazer: PauseOverlay/FailOverlay OnRetry call `Restart()` (not quick), so a play that was itself launched
    // by a quick restart still shows its intro after a menu Retry.
    #[test]
    fn a_menu_retry_through_the_loader_is_not_quick() {
        let mut flow = ScreenFlow::new(Mods::none());
        flow.state = State::Player(launch(true));
        let ended = PlayEnded { end: PlayEnd::Retry, results: false, failure: None };
        match flow.play_ended(ended) {
            Ok(Build::Loader(loading)) => assert!(!loading.launch().quick_restart),
            other => panic!("play_ended(Retry): {other:?}"),
        }
    }
}

