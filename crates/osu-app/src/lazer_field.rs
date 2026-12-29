//! lazer's osu!standard playfield with the Argon, Triangles or a file skin (`osu_lazer::playfield`) in a play: the host side of its feed.
//!
//! Under Presentation=Lazer the play draws the hit objects (circles, sliders, spinners) as lazer's
//! `OsuPlayfield` builds them, on a node tree of its own, instead of the legacy painter of `playfield.rs`. The painter stays
//! for Stable presentation and for the pieces `osu-lazer` has no port of yet (see `frame::compose`). A file skin builds lazer's
//! legacy pieces (`osu_lazer::legacy`) from the skin chain (`StackSource`, the user's skin over lazer's classic skin).
//!
//! The judge stays the one of the play (`Judging`, backed by `osu_judge::Judge`): each frame the field takes the judgements it
//! raised since the last frame (every judge update, input events included), runs one pass of lazer's playfield at the gameplay
//! clock's time, and applies them in order, each at its own result time. The field is built again when the judge forgets
//! (`Judging::hud_epoch`: instant restart, seek, a difficulty change) or the window changes size; objects the judge skipped
//! (practice seek) or has a result for already are left out of the new field, so a rebuilt field is the field a fresh play at
//! that time has.

use crate::input::Judging;
use osu_core::{HitObjectKind, PlayableBeatmap};
use osu_judge::Judgement;
use osu_lazer::legacy::LegacyFieldSkin;
use osu_lazer::argon::{ArgonSkin, SkinKind};
use osu_lazer::song_select::host::container;
use osu_lazer::triangles::TrianglesTextures;
use crate::mod_extras::ModExtras;
use osu_lazer::playfield::flashlight::{self, Flashlight, LiveSlider};
use osu_lazer::playfield::slider::MapPrep;
use osu_lazer::playfield::{Playfield, PlayfieldAssets, SpinnerStep, TrackingRestore};
use osu_render::{FontStore, Scene, UiImage};
use osu_ui::icons::{fa, IconStore};
use osu_ui::{v2, Anchor, Axes, BlendingParameters, Color4, ColourInfo, ClockId, EmitOptions, Emitter, Kind, NodeId, Texture, TextureStore, Tree};
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

/// Mouse moves kept for one frame: an 8 kHz mouse at 60 fps is about 140 a frame.
const MAX_CURSOR_MOVES: usize = 1024;

/// What loads from disk: the Torus fonts and the textures of the playfield. It is `Send`, so a thread can read it while the menu
/// is up ([`LazerField::from_parts`] then costs nothing).
pub struct Parts {
    fonts: FontStore,
    approach_circle: Texture,
    /// `Gameplay/osu/spinner-glow`
    spinner_glow: Texture,
    angle_right: Texture,
    angle_double_right: Texture,
    chevron_right: Texture,
    repeat_edge_piece: Texture,
    /// `Cursor/cursortrail`
    cursor_trail: Texture,
    /// The Triangles skin's pictures (`None` when the files are missing: that skin then cannot be drawn).
    triangles: Option<TrianglesTextures>,
    prewarm_images: Vec<UiImage>,
}

impl Parts {
    /// Reads the files of `assets` (`.assets/lazer`).
    pub fn read(assets: &Path) -> Result<Parts, String> {
        let mut fonts = FontStore::new(100.0);
        for w in ["Regular", "Light", "SemiBold", "Bold"] {
            fonts.add_font_files(assets, &format!("Fonts.Torus.Torus-{w}")).map_err(|e| e.to_string())?;
        }
        let mut textures = TextureStore::new(assets, "resources", 2.0);
        let mut get = |name: &str| textures.get(name).ok_or_else(|| format!("{name} is missing in {}", assets.display()));
        let approach_circle = get("Gameplay/osu/approachcircle")?;
        let spinner_glow = get("Gameplay/osu/spinner-glow")?;
        let repeat_edge_piece = get("Gameplay/osu/repeat-edge-piece")?;
        let cursor_trail = get("Cursor/cursortrail")?;
        let mut icons = IconStore::load(assets)?;
        let angle_right = icons.solid(fa::ANGLE_RIGHT).ok_or("FontAwesome-Solid has no angle-right")?;
        let angle_double_right = icons.solid(fa::ANGLE_DOUBLE_RIGHT).ok_or("FontAwesome-Solid has no angle-double-right")?;
        let chevron_right = icons.solid(fa::CHEVRON_RIGHT).ok_or("FontAwesome-Solid has no chevron-right")?;
        // `OsuFont.Numeric` (the Triangles skin's hit circle numbers and judgements)
        for w in ["Bold", "Light", "Black"] {
            fonts.add_font_files(assets, &format!("Fonts.Venera.Venera-{w}")).map_err(|e| e.to_string())?;
        }
        let triangles = match (textures.get("Gameplay/osu/disc"), textures.get("Gameplay/osu/ring-glow"), icons.solid('\u{f069}')) {
            (Some(disc), Some(ring_glow), Some(asterisk)) => Some(TrianglesTextures { disc, ring_glow, asterisk, pools: Default::default() }),
            _ => None,
        };
        // Pre-extract Argon/common judgement text, hit circle number glyphs and playfield sprites before gameplay starts.
        // Triangles-only glyphs (`Venera-Bold`) and sprites (`disc`, `ring_glow`, `asterisk`) are prewarmed in `set_skin`.
        let mut prewarm_images = Vec::new();
        fonts.prewarm_chars("Torus-Bold", "GREATOKMHIS0123456789", &mut prewarm_images);
        for tex in [&approach_circle, &spinner_glow, &angle_right, &angle_double_right, &chevron_right, &repeat_edge_piece, &cursor_trail] {
            prewarm_images.push(tex.image());
        }
        Ok(Parts { fonts, approach_circle, spinner_glow, angle_right, angle_double_right, chevron_right, repeat_edge_piece, cursor_trail, triangles, prewarm_images })
    }
}

/// What a play gives the field for one frame.
pub struct FieldView<'a> {
    pub map: &'a Arc<PlayableBeatmap>,
    /// The first mesh id of the map's slider bodies (`Playfield::slider_id_base` of the play's painter): see `osu_lazer::playfield::slider_mesh_id`.
    pub mesh_id_base: u64,
    /// Map time (ms): the gameplay clock.
    pub t: f64,
    /// The area the playfield fills (the window, or the `Gameplay` scaling rectangle) and where its corner is in the window.
    pub window: [f32; 2],
    pub origin: [f32; 2],
    /// The cursor in playfield coordinates (osu! pixels) and the two hit actions, for lazer's cursor.
    pub cursor: [f32; 2],
    pub left: bool,
    pub right: bool,
    /// `Player.IsBreakTime` (`Playfield::is_break_time`): the Flashlight's light grows in a break.
    pub in_break: bool,
}

impl FieldView<'_> {
    /// The cursor and keys of a play: the mouse once it moved over the window, else the auto cursor.
    pub fn input_of(pf: &crate::playfield::Playfield, t: f64, input: &crate::input::InputFrame) -> ([f32; 2], bool, bool) {
        let at = if input.mouse_seen { input.cursor } else { crate::cursor::auto_cursor(pf, t) };
        (at, input.z || input.mouse_left, input.x || input.mouse_right)
    }
}

/// Whether a play draws lazer's playfield: Presentation=Lazer, and the Argon or Triangles skin or a file skin (`legacy_skin`: the play
/// has one loaded, or will).
pub fn choose(presentation: crate::settings::Presentation, legacy_skin: bool, skin_choice: Option<&str>) -> bool {
    // OSU_RS_LEGACY_PLAYFIELD (any value) keeps the legacy painter, to measure one against the other.
    presentation == crate::settings::Presentation::Lazer
        && std::env::var_os("OSU_RS_LEGACY_PLAYFIELD").is_none()
        && (legacy_skin || matches!(crate::legacy::builtin_hud(skin_choice), Some(crate::legacy::BuiltinHud::Argon | crate::legacy::BuiltinHud::Triangles)))
}

/// The skin `choose` accepted: Legacy for a file skin, Triangles for the Triangles skin, else Argon.
pub fn skin_kind(skin_choice: Option<&str>, file_skin: bool) -> SkinKind {
    if file_skin {
        return SkinKind::Legacy;
    }
    match crate::legacy::builtin_hud(skin_choice) {
        Some(crate::legacy::BuiltinHud::Triangles) => SkinKind::Triangles,
        _ => SkinKind::Argon,
    }
}

/// What one play has built.
struct Built {
    /// `FailAnimationContainer.Content`: holds the black box and the playfield's host.
    host: NodeId,
    black: NodeId,
    flash: NodeId,
    playfield: Playfield,
    /// Flashlight: the node the light is drawn with (its state lives in `LazerField::light`, so a rebuilt field keeps it).
    flashlight: Option<NodeId>,
    epoch: u64,
    /// Objects left out of this field (skipped or judged before it was built): they never get a drawable.
    left_out: Vec<bool>,
    /// `settings::generation()` the cursor scale was set at.
    cursor_gen: u64,
    /// `ReplayAnalysisOverlay` when the play is a watched replay (`DrawableOsuRuleset.load` with a `ReplayPlayer`).
    analysis: Option<osu_lazer::replay_analysis::ReplayAnalysisOverlay>,
    /// `OsuRulesetSetting.ReplayCursorHideEnabled` as last applied to the cursor container.
    hide_cursor: bool,
}

/// The fonts, textures and node tree of lazer's playfield, and the playfield of the play in progress.
pub struct LazerField {
    tree: Tree,
    emitter: Emitter,
    approach_circle: Texture,
    spinner_glow: Texture,
    angle_right: Texture,
    angle_double_right: Texture,
    chevron_right: Texture,
    repeat_edge_piece: Texture,
    cursor_trail: Texture,
    triangles: Option<TrianglesTextures>,
    /// The skin of the play in progress (see [`LazerField::set_skin`]).
    skin: SkinKind,
    /// The pictures of the file skin read last, by the name they were read for (`load_file_skin`).
    legacy: Option<(String, Arc<LegacyFieldSkin>)>,
    size: [f32; 2],
    built: Option<Built>,
    /// Reused each frame.
    judgements: Vec<Judgement>,
    /// Nested judgements that restore live objects' state when a playfield is built again after a replay rebuild.
    restore: Vec<Judgement>,
    /// Transitions at their original times after a stall or a replay rebuild.
    restore_tracking: Vec<TrackingRestore>,
    spinner_steps: Vec<SpinnerStep>,
    /// Times a playfield was built in this play (tests and the timing line).
    builds: u32,
    /// Judgements the playfield has applied in this play.
    applied: u64,
    /// The trail's stopwatch: lazer's `CursorTrail` fades with its own real-time clock.
    started: Instant,
    /// Offscreen pictures: the trail's clock is the play's time, not the stopwatch (a picture run goes faster than real time, so the
    /// stopwatch would leave every part of a far jump alive and draw a long line).
    trail_on_play_time: bool,
    /// Offscreen pictures: the host step the trail clock stands at (lazer's trail clock moves once per host frame).
    trail_step: Option<f64>,
    /// The fail animation's effects are on the playfield (see [`LazerField::set_fail_progress`]).
    fail_active: bool,
    /// Hidden of the play, and the other visibility and light mods (see [`LazerField::set_mods`]).
    hidden: bool,
    extras: ModExtras,
    /// The Flashlight mod's light (`OsuFlashlight`): lives as long as the play, not as long as one built field.
    light: Option<Flashlight>,
    /// The mouse moves since the last `update`, for continuous trails, Classic particles and Flashlight.
    cursor_moves: Vec<[f32; 2]>,
    /// The last live position handed to the Flashlight: a sample at the same place is no move.
    last_move: Option<[f32; 2]>,
    sample_lengths: Option<Arc<osu_lazer::argon::SampleLengths>>,
    /// Reused each frame: the sliders the flashlight looks at.
    live: Vec<LiveSlider>,
    classic_combo_colours: Option<Vec<osu_ui::Color4>>,
    /// Glyph and playfield sprite UI images to upload into the renderer's atlas before the first frame of play.
    prewarm_images: Vec<UiImage>,
    triangles_prewarmed: bool,
    /// The watched replay's own frames (`Score.Replay.Frames` in lazer), for the analysis overlay; `None` in a live play.
    replay_frames: Option<Arc<[osu_judge::ReplayFrame]>>,
}

impl LazerField {
    /// Loads the fonts and textures from `assets` (`.assets/lazer`). Once per session.
    pub fn load(assets: &Path) -> Result<LazerField, String> {
        Ok(LazerField::from_parts(Parts::read(assets)?))
    }

    /// The tree around loaded parts: cheap.
    pub fn from_parts(parts: Parts) -> LazerField {
        let Parts { fonts, approach_circle, spinner_glow, angle_right, angle_double_right, chevron_right, repeat_edge_piece, cursor_trail, triangles, prewarm_images } = parts;
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let size = [1920.0, 1080.0];
        let root = tree.root();
        tree.set_size(root, v2(size[0], size[1]));
        LazerField { tree, emitter: Emitter::new(), approach_circle, spinner_glow, angle_right, angle_double_right, chevron_right, repeat_edge_piece, cursor_trail, triangles, skin: SkinKind::Argon, legacy: None, size, built: None, judgements: Vec::with_capacity(64), restore: Vec::with_capacity(64), restore_tracking: Vec::with_capacity(16), spinner_steps: Vec::new(), builds: 0, applied: 0, started: Instant::now(), trail_on_play_time: false, trail_step: None, fail_active: false, hidden: false, extras: ModExtras::default(), light: None, cursor_moves: Vec::new(), last_move: None, sample_lengths: None, live: Vec::new(), classic_combo_colours: None, prewarm_images, triangles_prewarmed: false, replay_frames: None }
    }

    /// Glyph and sprite UI images that should be uploaded to the atlas before the first frame of play.
    pub fn prewarm_images(&self) -> &[UiImage] {
        &self.prewarm_images
    }

    /// The skin the next playfield is built with (Argon until set). Triangles needs its pictures: without them it stays Argon.
    /// Decoded lengths for this play's slider parts and spinner ticks.
    pub fn set_sample_lengths(&mut self, lengths: Option<Arc<osu_lazer::argon::SampleLengths>>) {
        self.sample_lengths = lengths;
    }

    pub fn set_skin(&mut self, skin: SkinKind) {
        self.skin = skin;
        if skin == SkinKind::Triangles && !self.triangles_prewarmed {
            self.triangles_prewarmed = true;
            if let Some(fonts) = self.tree.fonts_mut() {
                fonts.prewarm_chars("Venera-Bold", "GREATOKMHIS0123456789", &mut self.prewarm_images);
            }
            if let Some(t) = &self.triangles {
                for tex in [&t.disc, &t.ring_glow, &t.asterisk] {
                    self.prewarm_images.push(tex.image());
                }
            }
        }
    }

    /// The combo colours lazer's classic skin gives the play of a built-in skin (Argon, Triangles) whose map's skin provides legacy
    /// resources with `BeatmapSkins` off (see `legacy::beatmap::MapSkin::classic_combo_colours`); `None` leaves the skin's own.
    pub fn set_classic_combo_colours(&mut self, colours: Option<Vec<osu_ui::Color4>>) {
        self.classic_combo_colours = colours;
    }

    /// Reads the pictures and settings of the opened file skin `opened` (the chain the play's legacy load
    /// already opened, the map's own skin first), once per skin: the next play with the same skin reuses them.
    pub(crate) fn load_file_skin(&mut self, opened: Option<&crate::legacy::OpenedSkin>, name: &str) -> Result<(), String> {
        let opened = opened.ok_or_else(|| format!("{name} is not a skin of image files"))?;
        if self.legacy.as_ref().is_some_and(|(n, _)| *n == opened.load_key) {
            return Ok(());
        }
        self.load_opened_skin(&opened.load_key, &opened.stack).map_err(|e| format!("the playfield pictures of {name}: {e}"))
    }

    /// The pictures of a skin chain already opened, as the file skin `name`.
    fn load_opened_skin(&mut self, name: &str, stack: &Arc<osu_skin::SkinStack>) -> Result<(), String> {
        self.install_file_skin(name, Self::read_file_skin(name, stack)?);
        Ok(())
    }

    /// The reading half of [`load_file_skin`](Self::load_file_skin): on any thread.
    pub(crate) fn read_file_skin(name: &str, stack: &Arc<osu_skin::SkinStack>) -> Result<crate::lazer_hud::FileSkin<LegacyFieldSkin>, String> {
        let source = crate::lazer_hud::StackSource::new(Arc::clone(stack));
        let mut stores = Vec::new();
        let mut skin = LegacyFieldSkin::load(&mut stores, &source, &format!("skin:{name}")).map_err(|e| e.to_string())?;
        // The playfield holds what it drew from: probed and uncropped decodes left in the cache go now.
        stack.clear_cache();
        // the window draws the judgements' particle explosions part by part
        skin.particle_quads = true;
        Ok((skin, stores))
    }

    pub(crate) fn install_file_skin(&mut self, name: &str, (mut skin, stores): crate::lazer_hud::FileSkin<LegacyFieldSkin>) {
        skin.adopt_fonts(&mut self.tree, stores);
        self.legacy = Some((name.to_string(), Arc::new(skin)));
    }

    /// Lets go of the file skin's pictures and glyph stores (a play with another skin comes next).
    pub fn clear_file_skin(&mut self) {
        if self.legacy.take().is_some() {
            self.tree.clear_font_store_slots();
        }
    }

    /// Glyph stores in the playfield tree (tests).
    pub fn font_store_count(&self) -> usize {
        self.tree.font_store_count()
    }

    /// Whether a file skin's pictures are held (tests).
    pub fn has_file_skin(&self) -> bool {
        self.legacy.is_some()
    }

    /// The pictures and settings of a skin chain already opened, as the file skin `name`.
    pub fn load_skin_stack(&mut self, name: &str, stack: osu_skin::SkinStack) -> Result<(), String> {
        let stack = Arc::new(stack);
        self.load_opened_skin(name, &stack).map_err(|e| format!("the playfield pictures of {name}: {e}"))
    }

    /// The mods of the play the next playfield is built with: Hidden (the play's), Traceable and Flashlight (lazer: `OsuModHidden`,
    /// `OsuModTraceable`, `OsuModFlashlight`).
    /// A press Alternate or Single Tap blocked: the cursor flashes red (see `Playfield::flash_cursor`). Nothing before the field is built.
    pub fn flash_cursor(&mut self) {
        if let Some(b) = self.built.as_mut() {
            b.playfield.flash_cursor(&mut self.tree);
        }
    }

    pub fn set_mods(&mut self, hidden: bool, extras: ModExtras) {
        self.hidden = hidden;
        self.extras = extras;
        self.restart();
    }

    /// The cursor trail fades on the play's time (offscreen pictures, which run faster than real time) instead of a stopwatch.
    pub fn set_trail_on_play_time(&mut self, on: bool) {
        self.trail_on_play_time = on;
    }

    pub fn set_trail_step(&mut self, at: f64) {
        self.trail_step = Some(at);
    }

    /// A new play: the playfield of the last play goes, the next `update` builds this play's.
    pub fn begin_play(&mut self) {
        self.end_play();
        self.restart();
        self.builds = 0;
        self.applied = 0;
        self.fail_active = false;
        self.replay_frames = None;
    }

    /// The watched replay's frames, for the analysis overlay (`Score.Replay.Frames`): set once the play begins as a replay.
    pub fn set_replay_frames(&mut self, frames: impl Into<Arc<[osu_judge::ReplayFrame]>>) {
        self.replay_frames = Some(frames.into());
    }

    /// An instant restart: lazer makes a new `Player`, so the Flashlight starts again (at 0, 0, full size) while the other drawables are
    /// rebuilt by the epoch change as before. A seek or a resize keeps the light (lazer has one `OsuFlashlight` for the whole play).
    pub fn restart(&mut self) {
        self.light = None;
        self.cursor_moves.clear();
        if self.wants_cursor_moves() {
            self.cursor_moves.reserve_exact(MAX_CURSOR_MOVES);
        }
        self.last_move = None;
    }

    /// `FailAnimationContainer.Start` and what it runs for 2.5 s, `ms` after it started (`None`: no fail animation): the content scales to 0.85 and
    /// turns by 1 degree (`OutQuart`), fades to grey (linear) over a black box, and the red flash layer fades out over a second.
    /// The hit objects drop, turn, shrink and fade on the gameplay clock (`applyToPlayfield`, `HitObjectContainer.FadeOut`), which the track
    /// slows down (see `AudioEngine::start_fail_effect`): `fail_time` is the gameplay time of the fail.
    pub fn set_fail_progress(&mut self, ms: Option<f64>, fail_time: f64) {
        let Some(b) = self.built.as_mut() else { return };
        let (host, black, flash) = (b.host, b.black, b.flash);
        match ms {
            Some(ms) => {
                if !b.playfield.is_failing() {
                    b.playfield.start_fail(&mut self.tree, fail_time);
                }
                self.fail_active = true;
                crate::frame::set_fail_transform(&mut self.tree, host, Some(ms));
                self.tree.set_alpha(black, 1.0);
                // redFlashLayer.FadeOutFromOne(1000): the layer's alpha 1 -> 0 over its Red 0.6 colour
                // lazer: `if (config.Get<bool>(OsuSetting.FadePlayfieldWhenHealthLow)) redFlashLayer.FadeOutFromOne(1000)`
                let flash_on = crate::settings::fade_playfield();
                self.tree.set_alpha(flash, if flash_on { (1.0 - ms / 1000.0).clamp(0.0, 1.0) as f32 } else { 0.0 });
            }
            None if self.fail_active => {
                self.fail_active = false;
                crate::frame::set_fail_transform(&mut self.tree, host, None);
                self.tree.set_alpha(black, 0.0);
                self.tree.set_alpha(flash, 0.0);
            }
            None => {}
        }
    }

    /// The nodes of `FailAnimationContainer` for tests: its `Content`, the black box inside it and the red flash layer.
    #[doc(hidden)]
    pub fn fail_nodes(&self) -> Option<(NodeId, NodeId, NodeId)> {
        self.built.as_ref().map(|b| (b.host, b.black, b.flash))
    }

    /// The play is over: the playfield's nodes are freed.
    pub fn end_play(&mut self) {
        if let Some(mut b) = self.built.take() {
            if let Some(node) = b.flashlight {
                self.emitter.shaders.set(node, None);
            }
            b.playfield.dispose_pools(&mut self.tree);
            self.tree.remove(b.host);
            self.tree.remove(b.flash);
        }
    }

    /// Whether a playfield is built (after the first `update` of a play).
    pub fn is_built(&self) -> bool {
        self.built.is_some()
    }

    /// How many times a playfield was built since `begin_play`.
    pub fn builds(&self) -> u32 {
        self.builds
    }

    /// How many judgements the playfield has applied since `begin_play`.
    pub fn applied(&self) -> u64 {
        self.applied
    }

    /// The Flashlight mod's light, for tests.
    pub fn flashlight(&self) -> Option<&Flashlight> {
        self.light.as_ref()
    }

    /// The tree, for tests.
    pub fn tree(&self) -> &Tree {
        &self.tree
    }

    /// The playfield of the play, for tests.
    pub fn playfield(&self) -> Option<&Playfield> {
        self.built.as_ref().map(|b| &b.playfield)
    }

    /// Feeds one frame: builds the playfield when the play has none or the judge forgot, takes the judgements, runs one pass.
    pub fn update(&mut self, judge: &mut dyn Judging, v: &FieldView) {
        self.update_for_player(judge, v, v.window, crate::frame::PlayerTransform::IDENTITY, &[]);
    }

    pub(crate) fn update_for_player(&mut self, judge: &mut dyn Judging, v: &FieldView, window: [f32; 2], player: crate::frame::PlayerTransform, passes: &[osu_judge::ReplayFrame]) {
        judge.set_field_feed(true);
        if v.window != self.size {
            // lazer: a resize rescales the existing playfield and its live drawables in place without recreating them
            self.size = v.window;
            let root = self.tree.root();
            self.tree.set_size(root, v2(v.window[0], v.window[1]));
            if let Some(b) = self.built.as_mut() {
                b.playfield.resize(&mut self.tree);
            }
        }
        crate::frame::set_player_transform(&mut self.tree, window, v.origin, player.scale, player.alpha);
        let epoch = judge.hud_epoch();
        let mut prep = None;
        if let Some(b) = self.built.as_ref().filter(|b| b.epoch != epoch) {
            prep = Some(Arc::clone(b.playfield.prep()));
            self.end_play();
        }
        let mut raised = std::mem::take(&mut self.judgements);
        raised.clear();
        judge.take_field_judgements(&mut raised);
        let mut restore = std::mem::take(&mut self.restore);
        restore.clear();
        let mut restore_tracking = std::mem::take(&mut self.restore_tracking);
        restore_tracking.clear();
        judge.take_field_restore_tracking(&mut restore_tracking);
        self.spinner_steps.clear();
        judge.take_field_spinner_steps(&mut self.spinner_steps);
        if self.built.is_none() {
            judge.take_field_restore(&mut restore);
            self.build(judge, v, epoch, prep);
        }
        if let (Some(b), Some(j)) = (self.built.as_mut(), judge.field_judge()) {
            // an object that has no drawable (left out, or not yet due) takes no result
            raised.retain(|r| !b.left_out[r.index] && v.t >= v.map.objects[r.index].start_time - v.map.objects[r.index].time_preempt);
            self.applied += raised.len() as u64;
            // lazer: OsuCursor reacts to `GameplayCursorSize` and `AutoCursorSize` at once, so a change in the overlay shows mid-play
            let generation = crate::settings::generation();
            if b.cursor_gen != generation {
                b.cursor_gen = generation;
                let s = crate::settings::current();
                b.playfield.set_show_cursor_trail(&mut self.tree, s.cursor_trail);
                b.playfield.set_show_cursor_ripples(s.cursor_ripples);
                b.playfield.set_map_colours(crate::settings::beatmap_colours(), s.combo_norm);
                b.playfield.set_cursor_size(&mut self.tree, s.cursor_size, s.auto_cursor_size, v.map.difficulty.cs);
                // lazer: DrawableOsuRuleset binds ReplayCursorHideEnabled (only with a ReplayPlayer) and the analysis bindables to the config
                let hide = self.replay_frames.is_some() && crate::settings::replay_hide_cursor();
                if b.hide_cursor != hide {
                    b.hide_cursor = hide;
                    b.playfield.set_cursor_faded(&mut self.tree, hide);
                }
                if let Some(a) = b.analysis.as_mut() {
                    a.bind.click_markers.set_silent(crate::settings::replay_click_markers());
                    a.bind.frame_markers.set_silent(crate::settings::replay_frame_markers());
                    a.bind.cursor_path.set_silent(crate::settings::replay_cursor_path());
                    a.bind.display_length.set_silent(crate::settings::replay_display_length() as f64);
                }
                b.playfield.set_slider_dev(&mut self.tree, s.slider_dev);
            }
            // lazer: ScalingContainer.updateSize: a container whose rectangle is not the whole screen masks its content, 10 px corners
            // (the fail animation keeps its own masking while it runs)
            let scaled = osu_render::view_state().play.is_some();
            if !self.fail_active && self.tree.node(b.host).masking != scaled {
                self.tree.set_masking(b.host, scaled);
            }
            self.tree.set_corner_radius(b.host, if scaled { osu_lazer::screen_scaling::CORNER_RADIUS } else { 0.0 });
            b.playfield.set_border_style(&mut self.tree, osu_lazer::playfield::border::PlayfieldBorderStyle::from_index(crate::settings::playfield_border() as usize));
            b.playfield.set_clock(&mut self.tree, v.t);
            b.playfield.set_trail_clock(if self.trail_on_play_time { self.trail_step.unwrap_or(v.t) } else { self.started.elapsed().as_secs_f64() * 1000.0 });
            b.playfield.set_break_time(v.in_break);
            if let Some(a) = b.analysis.as_mut() {
                a.update(&mut self.tree, v.t);
            }
            b.playfield.cursor_moves(&mut self.tree, &self.cursor_moves);
            b.playfield.set_input(&mut self.tree, v.cursor[0], v.cursor[1], v.left, v.right);
            // A rebuilt replay leaves the nested results of its still-live objects to restore their
            // drawables (a slider's hit head keeps its body snaked out, for example). Apply them
            // without the rebuilt history's judgement popups: when this frame has no new results they
            // go through the field's update with display_judgements off; otherwise slider results are
            // applied to the due drawables first and only spinner ticks (bonus results, which show no
            // judgement piece) join the new results in the update.
            restore.retain(|r| !b.left_out[r.index] && v.t >= v.map.objects[r.index].start_time - v.map.objects[r.index].time_preempt);
            restore_tracking.retain(|r| !b.left_out[r.index] && v.t >= v.map.objects[r.index].start_time - v.map.objects[r.index].time_preempt);
            // lazer: FrameStabilityContainer.UpdateSubTree applies the intermediate
            // changes before the final frame. Live results keep their judgement effects.
            if restore.is_empty() {
                b.playfield.begin_frame_with_steps(&mut self.tree, j, &raised, &restore_tracking, &self.spinner_steps);
            } else if raised.is_empty() {
                let display = b.playfield.display_judgements;
                b.playfield.display_judgements = false;
                b.playfield.begin_frame_with_steps(&mut self.tree, j, &restore, &restore_tracking, &self.spinner_steps);
                b.playfield.display_judgements = display;
            } else {
                if !restore_tracking.is_empty() || restore.iter().any(|r| matches!(&v.map.objects[r.index].kind, HitObjectKind::Slider(_))) {
                    b.playfield.create_due(&mut self.tree);
                }
                // Apply the old sliders' transitions before their nested results.
                // A new head in this same draw still needs its own pass history
                // when the playfield processes the live judgements below.
                restore_tracking.retain(|change| {
                    if restore.iter().any(|r| r.index == change.index) {
                        b.playfield.restore_tracking(&mut self.tree, std::slice::from_ref(change));
                        false
                    } else {
                        true
                    }
                });
                let mut spinner_restore = Vec::new();
                for r in restore.drain(..) {
                    match &v.map.objects[r.index].kind {
                        HitObjectKind::Spinner(_) => spinner_restore.push(r),
                        HitObjectKind::Slider(_) => b.playfield.apply_judgement(&mut self.tree, &r),
                        HitObjectKind::Circle => {}
                    }
                }
                spinner_restore.append(&mut raised);
                raised = spinner_restore;
                b.playfield.begin_frame_with_steps(&mut self.tree, j, &raised, &restore_tracking, &self.spinner_steps);
            }
            if let (Some(node), Some(settings)) = (b.flashlight, self.extras.flashlight) {
                // lazer keeps the one `OsuFlashlight` for the whole play: a rebuilt field (resize, seek, a difficulty change) goes on with it
                // where it was (position, size, an animation running); only a restart or a new play makes a new one (`restart`, `begin_play`)
                let light = self.light.get_or_insert_with(|| Flashlight::new(settings));
                // OsuFlashlight: follows the mouse, sizes by combo, dims while a slider is tracked
                b.playfield.live_sliders(&mut self.live);
                let window = |[x, y]: [f32; 2]| {
                    let w = Playfield::to_window(v.window, x, y);
                    [w[0] + v.origin[0], w[1] + v.origin[1]]
                };
                let combo = j.score().combo as i32;
                if !passes.is_empty() {
                    let steps = passes.iter().map(|p| (p.time, window([p.x, p.y])));
                    light.update_with_passes(v.t, steps, combo, v.in_break, &self.live);
                } else if self.cursor_moves.is_empty() {
                    light.update(v.t, window(v.cursor), combo, v.in_break, &self.live);
                } else {
                    light.update_with_moves(v.t, self.cursor_moves.iter().copied().map(window), combo, v.in_break, &self.live);
                }
                light.apply(&mut self.emitter.shaders, node, Playfield::pixels_per_osu_pixel(v.window));
            }
            b.playfield.finish_frame(&mut self.tree);
        }
        self.cursor_moves.clear();
        raised.clear();
        self.judgements = raised;
        restore.clear();
        self.restore = restore;
        restore_tracking.clear();
        self.restore_tracking = restore_tracking;
    }

    pub fn player_transform(&mut self, window: [f32; 2], scale: f32, alpha: f32) {
        let origin = crate::scaling::field_area(window).1;
        crate::frame::set_player_transform(&mut self.tree, window, origin, scale, alpha);
    }

    /// Whether an effect needs unmerged positions, in input order.
    pub fn wants_cursor_moves(&self) -> bool {
        self.extras.flashlight.is_some() || self.legacy_skin().is_none_or(|s| {
            s.cursor.particles.is_some() || s.cursor.trail.is_none() || !s.cursor.disjoint_trail
        })
    }

    /// One move in playfield coordinates. At most `2 * MAX_CURSOR_MOVES - 1` wait for the next frame; a flood past
    /// twice that drops the oldest half in one shift instead of shifting on every push (an 8 kHz mouse puts
    /// ~133k moves into one 60 Hz frame, and shifting 1024 entries per push measured 12.8 ms of that frame).
    pub fn push_cursor_move(&mut self, at: [f32; 2]) {
        if !self.wants_cursor_moves() {
            return;
        }
        if self.cursor_moves.len() >= MAX_CURSOR_MOVES * 2 {
            self.cursor_moves.drain(..MAX_CURSOR_MOVES);
        }
        self.cursor_moves.push(at);
    }

    /// A live sample for the cursor effects: a sample where the last one was (a key press carries the cursor too) is no move
    /// (framework: a mouse move event only when the position changes).
    pub fn push_live_move(&mut self, at: [f32; 2]) {
        if self.last_move != Some(at) {
            self.last_move = Some(at);
            self.push_cursor_move(at);
        }
    }


    pub fn set_cursor_visible(&mut self, visible: bool) {
        if let Some(b) = self.built.as_ref() {
            b.playfield.set_cursor_visible(&mut self.tree, visible);
        }
    }

    pub fn skin_is_triangles(&self) -> bool {
        self.skin == SkinKind::Triangles
    }

    pub fn legacy_skin(&self) -> Option<&LegacyFieldSkin> {
        self.legacy.as_ref().map(|(_, s)| s.as_ref())
    }

    /// Appends the playfield's drawing to `scene` in window pixels.
    pub fn draw(&mut self, scene: &mut Scene) {
        if self.built.is_none() {
            return;
        }
        self.tree.refresh();
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }

    fn build(&mut self, judge: &dyn Judging, v: &FieldView, epoch: u64, prep: Option<Arc<MapPrep>>) {
        let Some(j) = judge.field_judge() else { return };
        let left_out: Vec<bool> = (0..v.map.objects.len()).map(|i| j.is_skipped(i) || j.object_result(i).is_some()).collect();
        let root = self.tree.root();
        // FailAnimationContainer: Content (anchored in the centre), the black box under the ruleset, the red flash layer above it
        let content = container(&mut self.tree, root, "Container");
        self.tree.set_anchor(content, Anchor::CENTRE);
        self.tree.set_origin(content, Anchor::CENTRE);
        let black = self.tree.add(content, Kind::Box);
        self.tree.set_relative_size_axes(black, Axes::BOTH);
        self.tree.set_width(black, 1.0);
        self.tree.set_height(black, 1.0);
        self.tree.set_colour(black, ColourInfo::from_color4(Color4::BLACK));
        self.tree.set_alpha(black, 0.0);
        let host = container(&mut self.tree, content, "Container");
        let flash = self.tree.add(root, Kind::Box);
        self.tree.set_relative_size_axes(flash, Axes::BOTH);
        self.tree.set_width(flash, 1.0);
        self.tree.set_height(flash, 1.0);
        self.tree.set_colour(flash, ColourInfo::from_color4(Color4::new(1.0, 0.0, 0.0, 0.6)));
        self.tree.set_blending(flash, BlendingParameters::ADDITIVE);
        self.tree.set_alpha(flash, 0.0);
        let skin = match (self.skin, &self.triangles, &self.legacy) {
            (SkinKind::Legacy, _, Some((_, l))) => ArgonSkin::legacy(self.approach_circle.clone(), Arc::clone(l)).with_default_pieces(self.triangles.clone()),
            (SkinKind::Triangles, Some(t), _) => ArgonSkin::triangles(self.approach_circle.clone(), t.clone()),
            _ => ArgonSkin::new(self.approach_circle.clone()).with_spinner_glow(self.spinner_glow.clone()),
        };
        let mut skin = skin;
        if let Some(c) = self.classic_combo_colours.as_ref().filter(|_| matches!(self.skin, SkinKind::Argon | SkinKind::Triangles)) {
            // lazer: `SkinProvidingContainer.GetConfig` asks the map's skin, then the classic skin behind it (`AllowColourLookup`), before the parent's
            skin.combo_colours = c.clone();
        }
        skin.sample_lengths = self.sample_lengths.clone();
        // lazer: `Player` binds `rulesetSkinProvider.BeatmapColours` to the setting
        skin.use_map_colours = crate::settings::beatmap_colours();
        // lazer: `OsuSetting.HitLighting`, read by the main circle piece when it loads and by each judgement when it animates
        let cfg = crate::settings::current();
        skin.hit_lighting = cfg.hit_lighting;
        osu_lazer::legacy::judgement::set_particles(cfg.hit_lighting);
        // lazer: `OsuRulesetConfigManager` (read when each drawable loads) and `ComboColourNormalisationAmount`
        skin.hit_animations = cfg.hit_animations;
        skin.snaking_in = cfg.snaking_in;
        skin.snaking_out = cfg.snaking_out;
        skin.combo_colour_normalisation = cfg.combo_norm;
        let assets = PlayfieldAssets { angle_right: self.angle_right.clone(), angle_double_right: self.angle_double_right.clone(), chevron_right: self.chevron_right.clone(), repeat_edge_piece: self.repeat_edge_piece.clone(), cursor_trail: self.cursor_trail.clone() };
        let mut playfield = Playfield::with_prep(&mut self.tree, host, ClockId(0), Arc::clone(v.map), skin, assets, v.mesh_id_base, prep);
        playfield.exclude(&left_out);
        // lazer: `OsuSetting.IncreaseFirstObjectVisibility` (`ModWithVisibilityAdjustment`)
        let mut vis = self.extras.visibility(self.hidden);
        vis.increase_first_object_visibility = cfg.first_object_vis;
        playfield.set_visibility(vis);
        // lazer: `OsuCursorContainer` fades the trail to 0 when `ShowCursorTrail` is off
        playfield.set_show_cursor_trail(&mut self.tree, cfg.cursor_trail);
        playfield.set_show_cursor_ripples(cfg.cursor_ripples);
        // lazer: DrawableOsuRuleset.load (with a ReplayPlayer): the analysis overlay in the playfield adjustment container
        let analysis = self.replay_frames.as_ref().map(|frames| {
            let parent = playfield.playfield_node();
            let bind = osu_lazer::replay_analysis::AnalysisBindables::new();
            let mesh_base = v.mesh_id_base + v.map.objects.len() as u64 + 1024;
            osu_lazer::replay_analysis::ReplayAnalysisOverlay::new(&mut self.tree, parent, Arc::clone(frames), bind, mesh_base)
        });
        playfield.set_slider_dev(&mut self.tree, cfg.slider_dev || crate::settings::slider_dev());
        // DrawableRuleset.Overlays: the flashlight over the playfield, the cursor drawn above it (a proxy)
        let flashlight = self.extras.flashlight.map(|_| {
            let node = flashlight::add_node(&mut self.tree, content);
            let layer = self.tree.add(content, Kind::Container);
            self.tree.create_proxy(layer, playfield.cursor_node());
            node
        });
        self.builds += 1;
        self.built = Some(Built { host: content, black, flash, playfield, flashlight, epoch, left_out, cursor_gen: u64::MAX , analysis, hide_cursor: false });
    }
}
