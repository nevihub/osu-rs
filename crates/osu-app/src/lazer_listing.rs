//! Presentation=Lazer: lazer's beatmap listing (ported in `osu_lazer::beatmap_listing`) over whatever screen is up, fed by the beatmap mirror
//! (`osu_mirror`, on worker threads: `listing_net.rs`). It opens from the main menu's browse button, the toolbar's beatmap listing button and
//! Ctrl+B, and only while the "Online beatmap downloads" setting is on: with it off the buttons are greyed and nothing here sends a request.
//!
//! Like the settings overlay (`lazer_settings.rs`) it has its own tree and input manager and sits above the screens; the window's events reach
//! it first while it is open (`route`). A downloaded set is unpacked into the songs folder and the library is opened again in the background
//! (`loader::reopen_in_background`), so the song list shows it without a restart.
//!
//! The check button of a downloaded card (`ListingEvent::Present`) closes the listing and queues the set's
//! online id for the window owner ([`take_present`]), which opens song select on the set; while the library
//! reopen the import started is still running, the menu keeps the request pending and applies it when the
//! reopened library is swapped in.

use crate::listing_net::{DownloadState, Net, Reply};
use crate::settings;
use osu_lazer::beatmap_listing::{BeatmapListingOverlay, CardState, ListingCard, ListingEvent, ListingGlyphs, MAX_COVERS};
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::song_select::host::{ScaledHost, set_scaling, HostSample};
use osu_mirror::{Mirror, SearchQuery, SetCard, StatusFilter, UreqHttp};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::rc::Rc;
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

pub struct LazerListing {
    tree: Tree,
    input: InputManager,
    overlay: BeatmapListingOverlay,
    emitter: Emitter,
    content: NodeId,
    size: Vec2,
    started: Instant,
    last_ms: Option<f64>,
    first: bool,
    inputs: Vec<Input>,
    samples: Rc<RefCell<Vec<HostSample>>>,
    bank: crate::lazer_select::SampleBank,
    net: Option<Net>,
    rx: Option<Receiver<Reply>>,
    /// the mirror address the net was made for
    net_url: String,
    /// the search the replies belong to
    epoch: u64,
    page: usize,
    query: (String, usize),
    /// the sets of the answers so far (a card's download needs its title and artist)
    sets: HashMap<u64, SetCard>,
    states: HashMap<u64, CardState>,
    /// online ids of the sets already in the library
    known: HashSet<u64>,
    covers_asked: HashSet<u64>,
    covers_shown: usize,
    /// a set was imported since the last [`take_imported`](Self::take_imported)
    imported: bool,
    /// the online id of the set the check button of a downloaded card asked to open since the last
    /// [`take_present`](Self::take_present)
    present: Option<u64>,
}

/// `yyyy-MM-dd` of an osu!web timestamp.
fn day(date: &Option<String>) -> String {
    date.as_deref().map(|d| d.chars().take(10).collect()).unwrap_or_default()
}

pub fn card_of(s: &SetCard, unicode: bool) -> ListingCard {
    ListingCard {
        id: s.id,
        title: s.title(unicode).to_string(),
        artist: s.artist(unicode).to_string(),
        creator: s.creator.clone(),
        status: s.status.clone(),
        play_count: s.play_count,
        favourites: s.favourite_count,
        date: day(&s.date),
        stars: s.difficulties.iter().map(|d| d.stars).collect(),
    }
}

fn glyphs(assets: &Path) -> ListingGlyphs {
    let Ok(mut store) = osu_ui::icons::IconStore::load(assets) else { return ListingGlyphs::default() };
    ListingGlyphs {
        search: store.solid('\u{f002}'),
        download: store.solid('\u{f019}'),
        check: store.solid('\u{f00c}'),
        play: store.solid('\u{f04b}'),
        heart: store.solid('\u{f004}'),
        calendar: store.font_awesome("FontAwesome-Regular", '\u{f073}'),
    }
}

impl LazerListing {
    /// Builds the overlay (fonts and glyphs are read from `assets`). No network is touched.
    pub fn new(fonts: FontStore, assets: &Path, size: [f32; 2]) -> LazerListing {
        let size = v2(size[0], size[1]);
        let ScaledHost { mut tree, mut input, content, samples } = ScaledHost::new(fonts, size);
        let overlay = BeatmapListingOverlay::new(&mut tree, &mut input, content, glyphs(assets), LastHoverPlayback::default());
        LazerListing {
            tree,
            input,
            overlay,
            emitter: Emitter::new(),
            content,
            size,
            started: Instant::now(),
            last_ms: None,
            first: true,
            inputs: Vec::new(),
            samples,
            bank: crate::lazer_select::SampleBank::new(Some(assets.to_path_buf())),
            net: None,
            rx: None,
            net_url: String::new(),
            epoch: 0,
            page: 0,
            query: (String::new(), 0),
            sets: HashMap::new(),
            states: HashMap::new(),
            known: HashSet::new(),
            covers_asked: HashSet::new(),
            covers_shown: 0,
            imported: false,
            present: None,
        }
    }

    /// Gives the overlay its network (the tests give it a fake one).
    pub fn set_net(&mut self, net: Net, rx: Receiver<Reply>, url: &str) {
        self.net = Some(net);
        self.rx = Some(rx);
        self.net_url = url.to_string();
    }

    /// The network of the real mirror, made when the overlay opens with the setting on (and again when the address changed).
    fn ensure_net(&mut self) {
        let s = settings::current();
        if !s.online_downloads {
            return;
        }
        if self.net.is_some() && self.net_url == s.mirror_url {
            return;
        }
        let mirror = Mirror::new(Arc::new(UreqHttp::new()), &s.mirror_url, Arc::clone(settings::online_switch()));
        let (net, rx) = Net::new(mirror, crate::loader::maps_dir(), crate::loader::songs_dir());
        self.set_net(net, rx, &s.mirror_url);
    }

    /// The online ids of the sets the library has (a card of one of them shows "In your library").
    pub fn set_known(&mut self, ids: HashSet<u64>) {
        self.known = ids;
        for id in self.overlay.card_ids() {
            if self.known.contains(&id) && !matches!(self.states.get(&id), Some(CardState::Downloading(_) | CardState::Importing)) {
                self.states.insert(id, CardState::Done);
                self.overlay.set_card_state(&mut self.tree, id, CardState::Done);
            }
        }
    }

    /// A set was imported since the last call: the library has to be opened again.
    pub fn take_imported(&mut self) -> bool {
        std::mem::take(&mut self.imported)
    }

    /// The online id `ListingEvent::Present` last asked to open in song select since the last call.
    pub fn take_present(&mut self) -> Option<u64> {
        self.present.take()
    }

    pub fn play_samples(&mut self, engine: &osu_audio::AudioEngine) {
        for (name, frequency) in self.overlay.take_search_samples() {
            self.samples.borrow_mut().push(HostSample { name, frequency, volume: 1.0, balance: 0.0 });
        }
        let pending = std::mem::take(&mut *self.samples.borrow_mut());
        for s in &pending {
            self.bank.play(engine, s);
        }
    }

    pub fn is_open(&self) -> bool {
        self.overlay.is_shown()
    }

    pub fn visible(&self) -> bool {
        self.overlay.is_visible(&self.tree)
    }

    pub fn open(&mut self) {
        self.ensure_net();
        self.overlay.show(&mut self.tree);
    }

    pub fn close(&mut self) {
        self.overlay.hide(&mut self.tree);
    }

    pub fn toggle(&mut self) {
        if self.is_open() {
            self.close();
        } else {
            self.open();
        }
    }

    pub fn resize(&mut self, w: f32, h: f32) {
        let size = v2(w, h);
        if size == self.size {
            return;
        }
        self.size = size;
        let root = self.tree.root();
        self.tree.set_size(root, size);
        set_scaling(&mut self.tree, self.content, size);
    }

    // ---- input (window pixels) ----

    pub fn mouse_move(&mut self, p: [f32; 2]) {
        self.inputs.push(Input::MouseMove(v2(p[0], p[1])));
    }

    /// The cursor left the window: hover clears (framework: `UserInputManager.HandleHoverEvents` with `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.inputs.push(Input::CursorLeft);
    }

    pub fn mouse_button(&mut self, b: MouseButton, down: bool) {
        self.inputs.push(Input::MouseButton(b, down));
    }

    pub fn scroll(&mut self, notches: f32) {
        self.scroll_delta(v2(0.0, notches), false);
    }

    /// A wheel movement on both axes (a touchpad's sideways swipe included).
    pub fn scroll_delta(&mut self, delta: Vec2, precise: bool) {
        self.inputs.push(Input::Scroll { delta, precise });
    }

    /// One IME event for the search box.
    pub fn ime(&mut self, event: &osu_ui::ImeEvent) {
        self.overlay.ime(&mut self.tree, event);
    }

    /// Escape closes; Backspace and typed text go to the search box.
    pub fn key_down(&mut self, code: KeyCode, text: Option<&str>, ctrl: bool) {
        if code == KeyCode::Escape {
            self.close();
            return;
        }
        if ctrl {
            return;
        }
        match code {
            KeyCode::Backspace => self.overlay.backspace(&mut self.tree),
            _ => {
                if let Some(t) = text.filter(|t| t.chars().all(|c| !c.is_control())) {
                    self.overlay.type_text(&mut self.tree, t);
                }
            }
        }
    }

    // ---- frames ----

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    /// One frame at the wall clock: the overlay's own frame, then its requests to the network and the network's answers.
    pub fn frame(&mut self) {
        let t = self.now();
        let dt = self.last_ms.map_or(0.0, |l| (t - l).max(0.0));
        self.last_ms = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        // lazer: `overlayOffsetContainer.Padding.Top = toolbarOffset`: the overlay sits below the toolbar
        let inset = osu_lazer::screen_fx::layout().top_inset;
        osu_lazer::ui_scale::refresh(&mut self.tree, self.content);
        self.tree.set_padding(self.content, MarginPadding { left: 0.0, top: inset, right: 0.0, bottom: 0.0 });
        if self.first {
            self.first = false;
            self.tree.update();
        }
        let inputs = std::mem::take(&mut self.inputs);
        self.input.update(&mut self.tree, t, &inputs);
        self.overlay.update(&mut self.tree, t);
        self.tree.update();
        self.overlay.update_after_children(&mut self.tree, dt);
        self.tree.update();
        self.handle_events();
        self.handle_replies();
    }

    fn handle_events(&mut self) {
        for e in self.overlay.take_events() {
            match e {
                ListingEvent::Search { text, status } => {
                    self.epoch += 1;
                    self.page = 0;
                    self.query = (text, status);
                    self.ask(true);
                }
                ListingEvent::NextPage => {
                    self.page += 1;
                    self.ask(false);
                }
                ListingEvent::Download(id) => self.start_download(id),
                ListingEvent::Present(id) => {
                    self.present = Some(id);
                    self.close();
                }
            }
        }
    }

    fn ask(&mut self, first: bool) {
        let Some(net) = &self.net else {
            self.overlay.set_loading(&mut self.tree, false);
            self.overlay.page_finished(false);
            self.overlay.set_message(&mut self.tree, Some("online downloads are off: turn them on in the settings"));
            return;
        };
        let status = StatusFilter::ALL.get(self.query.1).copied().unwrap_or_default();
        net.search(self.epoch, first, SearchQuery { text: self.query.0.clone(), status, offset: self.page * osu_mirror::PAGE_SIZE });
    }

    fn start_download(&mut self, id: u64) {
        let (Some(net), Some(set)) = (&self.net, self.sets.get(&id)) else { return };
        net.download(id, osu_mirror::file_stem(set));
        self.states.insert(id, CardState::Downloading(0.0));
        self.overlay.set_card_state(&mut self.tree, id, CardState::Downloading(0.0));
    }

    fn handle_replies(&mut self) {
        let Some(rx) = &self.rx else { return };
        let replies: Vec<Reply> = rx.try_iter().take(64).collect();
        let unicode = settings::show_unicode();
        for r in replies {
            match r {
                Reply::Page { epoch, first, result } => {
                    if epoch != self.epoch {
                        continue;
                    }
                    match result {
                        Ok(page) => {
                            for s in &page.cards {
                                self.sets.insert(s.id, s.clone());
                            }
                            let cards: Vec<ListingCard> = page.cards.iter().map(|s| card_of(s, unicode)).collect();
                            self.overlay.set_page(&mut self.tree, &mut self.input, &cards, first, page.more);
                            self.overlay.page_finished(page.more);
                            for c in &cards {
                                let state = match self.states.get(&c.id) {
                                    Some(s) => Some(s.clone()),
                                    None if self.known.contains(&c.id) => Some(CardState::Done),
                                    None => None,
                                };
                                if let Some(s) = state {
                                    self.overlay.set_card_state(&mut self.tree, c.id, s);
                                }
                            }
                            self.ask_covers();
                        }
                        Err(e) => {
                            self.overlay.set_loading(&mut self.tree, false);
                            self.overlay.page_finished(false);
                            if first {
                                self.overlay.set_message(&mut self.tree, Some(&format!("could not load the listing: {e}")));
                            } else {
                                self.page = self.page.saturating_sub(1);
                            }
                        }
                    }
                }
                Reply::Cover { id, width, height, rgba } => {
                    if self.covers_shown >= MAX_COVERS {
                        continue;
                    }
                    if let Some(t) = Texture::from_rgba_large(&format!("listing-cover-{id}"), "listing", rgba, width, height, 1.0) {
                        self.covers_shown += 1;
                        self.overlay.set_cover(&mut self.tree, id, t);
                    }
                }
                Reply::Download { id, state } => {
                    let card = match state {
                        DownloadState::Downloading(f) => CardState::Downloading(f),
                        DownloadState::Importing => CardState::Importing,
                        DownloadState::Imported => {
                            self.imported = true;
                            CardState::Done
                        }
                        DownloadState::Failed(why) => CardState::Failed(why),
                    };
                    self.states.insert(id, card.clone());
                    self.overlay.set_card_state(&mut self.tree, id, card);
                }
            }
        }
    }

    fn ask_covers(&mut self) {
        let Some(net) = &self.net else { return };
        for id in self.overlay.cards_without_cover() {
            if !self.covers_asked.insert(id) {
                continue;
            }
            if let Some(url) = self.sets.get(&id).and_then(|s| s.cover_url.clone()) {
                net.cover(id, url);
            }
        }
    }

    /// Appends the overlay's drawing to `scene` in window pixels.
    pub fn draw(&mut self, scene: &mut Scene) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }
}

// ---- the hub's copy and the window's events ----

/// The listing search box's IME candidate-window rectangle (window pixels), if it has the focus.
pub fn ime_rect() -> Option<(osu_ui::Vec2, osu_ui::Vec2)> {
    crate::hub::with(|h| {
        let l = h.lazer_listing.as_ref()?;
        if l.is_open() { l.overlay.ime_rect(&l.tree) } else { None }
    })
}

/// Whether the listing is up and taking input.
pub fn is_open() -> bool {
    crate::hub::with(|h| h.lazer_listing.as_ref().is_some_and(LazerListing::is_open))
}

fn ensure(size: [f32; 2]) -> bool {
    if crate::hub::with(|h| h.lazer_listing.is_some()) {
        return true;
    }
    let Some(assets) = crate::skin::asset_dir() else {
        crate::diag_warn!("beatmap listing unavailable: no .assets/lazer folder");
        return false;
    };
    let fonts = match crate::lazer_select::read_fonts(&assets) {
        Ok(f) => f,
        Err(e) => {
            crate::diag_warn!("beatmap listing unavailable: {e}");
            return false;
        }
    };
    let built = LazerListing::new(fonts, &assets, size);
    crate::hub::with(|h| h.lazer_listing = Some(built));
    true
}

/// The browse button, the toolbar button and Ctrl+B: opens or closes the listing. Does nothing while the downloads setting is off.
/// `known` is the online ids of the library's sets. False: not available.
pub fn toggle(window: [f32; 2], known: impl FnOnce() -> HashSet<u64>) -> bool {
    if !settings::online_downloads() || !ensure(window) {
        return false;
    }
    let known = known();
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_listing.as_mut() {
            l.resize(window[0], window[1]);
            l.set_known(known);
            l.toggle();
        }
    });
    true
}

pub fn close() {
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_listing.as_mut() {
            l.close();
        }
    });
}

/// A set was imported since the last call.
pub fn take_imported() -> bool {
    crate::hub::with(|h| h.lazer_listing.as_mut().is_some_and(LazerListing::take_imported))
}

/// The online id the check button of a downloaded card last asked to open in song select, if any.
pub fn take_present() -> Option<u64> {
    crate::hub::with(|h| h.lazer_listing.as_mut().and_then(LazerListing::take_present))
}

/// The library's sets changed: the cards of sets it has now say so.
pub fn set_known(ids: HashSet<u64>) {
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_listing.as_mut() {
            l.set_known(ids);
        }
    });
}

/// Draws the listing on top of `scene` (a frame costs nothing while it is closed and gone).
pub fn paint(scene: &mut Scene, window: (u32, u32)) {
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_listing.as_mut().filter(|l| l.visible()) {
            l.resize(window.0 as f32, window.1 as f32);
            l.frame();
            l.draw(scene);
        }
    });
}

pub fn play_samples(engine: &osu_audio::AudioEngine) {
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_listing.as_mut() {
            l.play_samples(engine);
        }
    });
}

/// The window's events while the listing is open: it takes every pointer and key event (Ctrl+O, Ctrl+F11 and Ctrl+B excepted).
/// Returns true when the event is used up.
pub fn route(event: &WindowEvent, mods: ModifiersState) -> bool {
    if !is_open() {
        return false;
    }
    crate::hub::with(|h| {
        let Some(l) = h.lazer_listing.as_mut() else { return false };
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let p = [position.x as f32, position.y as f32];
                h.pointer = p;
                l.mouse_move(p);
                true
            }
            WindowEvent::CursorLeft { .. } => {
                l.mouse_leave();
                // not used up: the screen under the overlay hears the cursor leave too (framework `HandleHoverEvents`
                // follows `CursorInWindow` for every input manager), so its hover does not come back stale on close
                false
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(b) = crate::input_modes::ui_button(*button) {
                    l.mouse_button(b, *state == ElementState::Pressed);
                }
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta, precise) = crate::scroll_input::from_winit(delta);
                l.scroll_delta(delta, precise);
                true
            }
            WindowEvent::Ime(ime) => {
                l.ime(&crate::game::ime_event_of(ime));
                true
            }
            WindowEvent::KeyboardInput { event: ke, .. } => {
                let PhysicalKey::Code(code) = ke.physical_key else { return true };
                // the global keys the window owner handles first
                if mods.control_key() && matches!(code, KeyCode::KeyO | KeyCode::F11 | KeyCode::KeyB) {
                    return false;
                }
                if ke.state == ElementState::Pressed {
                    l.key_down(code, ke.text.as_ref().map(|t| t.as_str()), mods.control_key());
                }
                true
            }
            _ => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::listing_net::Net;
    use osu_mirror::{Http, HttpResponse, MirrorError};
    use std::io::Cursor;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    struct Fake {
        calls: AtomicUsize,
        search: Vec<u8>,
    }

    impl Http for Fake {
        fn get(&self, url: &str) -> Result<HttpResponse, MirrorError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let body = if url.contains("/api/v2/search") { self.search.clone() } else { b"nope".to_vec() };
            Ok(HttpResponse { status: if url.contains("/api/v2/search") { 200 } else { 404 }, content_length: Some(body.len() as u64), body: Box::new(Cursor::new(body)) })
        }
    }

    const JSON: &str = r#"[
      {"id": 11, "title": "One", "artist": "A", "creator": "C", "status": "ranked", "play_count": 5, "favourite_count": 2, "ranked_date": "2026-01-02T03:04:05Z", "beatmaps": [{"version": "e", "mode_int": 0, "difficulty_rating": 2.0}]},
      {"id": 12, "title": "Two", "artist": "A", "creator": "C", "status": "loved", "beatmaps": [{"version": "h", "mode_int": 0, "difficulty_rating": 5.5}]}
    ]"#;

    fn listing(on: bool) -> Option<(LazerListing, Arc<Fake>, tempfile::TempDir)> {
        let assets = crate::skin::asset_dir()?;
        let fonts = crate::lazer_select::read_fonts(&assets).ok()?;
        let mut l = LazerListing::new(fonts, &assets, [1366.0, 768.0]);
        let fake = Arc::new(Fake { calls: AtomicUsize::new(0), search: JSON.as_bytes().to_vec() });
        let dir = tempfile::tempdir().unwrap();
        let mirror = Mirror::new(fake.clone(), "https://mirror.test", Arc::new(AtomicBool::new(on)));
        let (net, rx) = Net::new(mirror, dir.path().join("maps"), dir.path().join("songs"));
        l.set_net(net, rx, "https://mirror.test");
        Some((l, fake, dir))
    }

    fn pump(l: &mut LazerListing, ms: u64) {
        let end = Instant::now() + std::time::Duration::from_millis(ms);
        while Instant::now() < end {
            l.frame();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn opening_the_listing_searches_and_shows_the_cards() {
        let Some((mut l, fake, _dir)) = listing(true) else { return };
        l.overlay.show(&mut l.tree);
        pump(&mut l, 800);
        assert_eq!(l.overlay.card_ids(), vec![11, 12]);
        assert!(fake.calls.load(Ordering::SeqCst) >= 1);
        let c = card_of(&l.sets[&11], false);
        assert_eq!((c.title.as_str(), c.date.as_str(), c.play_count), ("One", "2026-01-02", 5));
    }

    /// The check button of a card that is in the library: the listing closes and the set's online id is
    /// queued for the window owner (the menu's "go to the beatmap"), taken once.
    #[test]
    fn clicking_the_check_of_a_downloaded_card_queues_its_present() {
        let Some((mut l, _fake, _dir)) = listing(true) else { return };
        l.overlay.show(&mut l.tree);
        pump(&mut l, 800);
        assert_eq!(l.overlay.card_ids(), vec![11, 12]);
        l.set_known(HashSet::from([11]));
        // over the first card's button (its column is the card's right edge), let it fade in, then click
        let n = l.overlay.card_node(11).expect("card 11");
        let on_button = l.tree.to_screen_space(n, v2(345.0 - 13.0, 40.0));
        l.mouse_move([on_button.x, on_button.y]);
        pump(&mut l, 600);
        l.mouse_button(osu_ui::MouseButton::Left, true);
        pump(&mut l, 150);
        l.mouse_button(osu_ui::MouseButton::Left, false);
        pump(&mut l, 300);
        assert_eq!(l.take_present(), Some(11));
        assert_eq!(l.take_present(), None, "taken once");
        assert!(!l.is_open(), "the listing closed");
    }

    /// Setting off: the overlay can be built, shown and clicked, and not one request leaves the process.
    #[test]
    fn with_the_setting_off_nothing_is_requested() {
        let Some((mut l, fake, dir)) = listing(false) else { return };
        l.overlay.show(&mut l.tree);
        pump(&mut l, 600);
        l.overlay.type_text(&mut l.tree, "freedom");
        pump(&mut l, 600);
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
        assert_eq!(l.overlay.card_count(), 0);
        assert!(!dir.path().join("maps").exists());
    }

    #[test]
    fn the_setting_defaults_to_off_and_the_address_is_a_setting() {
        let d = settings::Settings::default();
        assert!(!d.online_downloads);
        assert_eq!(d.mirror_url, osu_mirror::DEFAULT_BASE_URL);
        let back = settings::Settings::from_json(&serde_json::json!({ "online_downloads": true, "mirror_url": " https://other.example " }), &d);
        assert!(back.online_downloads);
        assert_eq!(back.mirror_url, "https://other.example");
        assert!(!settings::Settings::from_json(&d.to_json(), &d).online_downloads);
    }
}
