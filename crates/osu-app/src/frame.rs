//! One frame of the game screen: playfield, cursor and HUD.

use crate::cursor::{auto_cursor, Trail};
use crate::hud::{self, HudData, HudInfo};
use crate::input::InputFrame;
use crate::lazer_field::LazerField;
use crate::lazer_hud::LazerHud;
use crate::legacy::Legacy;
use crate::playfield::{DrawCtx, Playfield};
use crate::skin;
use osu_render::Scene;
use osu_ui::{Easing, Tree, v2};
use std::time::Instant;

pub(crate) const PLAYER_ENTER_MS: f64 = 750.0;
pub(crate) const PLAYER_VISIBLE_MS: f64 = 500.0;
const PLAYER_EXIT_MS: f64 = 250.0;

// lazer: Player.cs Player.OnEntering
pub(crate) fn player_entry(elapsed_ms: f64) -> (f32, f32) {
    let scale = 0.7 + 0.3 * Easing::OutQuint.apply((elapsed_ms / PLAYER_ENTER_MS).clamp(0.0, 1.0)) as f32;
    let alpha = ((elapsed_ms - 250.0) / (PLAYER_VISIBLE_MS - 250.0)).clamp(0.0, 1.0) as f32;
    (scale, alpha)
}

#[derive(Clone, Copy)]
pub(crate) struct PlayerTransform {
    pub scale: f32,
    pub alpha: f32,
}

impl PlayerTransform {
    pub const IDENTITY: Self = Self { scale: 1.0, alpha: 1.0 };

    pub fn for_tree_update(self) -> Self {
        // Hidden geometry has no use for a changing transform.
        if self.alpha == 0.0 { Self { scale: 1.0, alpha: 0.0 } } else { self }
    }

    fn position(self, window: [f32; 2], pos: [f32; 2]) -> [f32; 2] {
        std::array::from_fn(|i| window[i] * 0.5 * (1.0 - self.scale) + pos[i] * self.scale)
    }
}

pub(crate) struct PracticeEntry {
    pub holding: bool,
}

impl PracticeEntry {
    pub fn new(first: f64, lead_in: f64) -> Self {
        Self { holding: first > lead_in }
    }

    pub fn ready(&self, player: PlayerTransform) -> bool {
        self.holding && player.alpha == 1.0
    }
}

pub(crate) fn set_player_transform(tree: &mut Tree, window: [f32; 2], origin: [f32; 2], scale: f32, alpha: f32) {
    let root = tree.root();
    let [x, y] = (PlayerTransform { scale, alpha }).position(window, origin);
    tree.set_position(root, v2(x, y));
    tree.set_scale(root, v2(scale, scale));
    tree.set_alpha(root, alpha);
}

// lazer: Player.cs Player.OnSuspending / fadeOut
pub(crate) struct OutgoingPlayer {
    pub field: Option<LazerField>,
    pub hud: Option<LazerHud>,
    pub since: Instant,
    pub cinema: bool,
    /// Fast mode: the outgoing play does not fade out over the results screen.
    pub fast: bool,
}

fn player_exit_alpha(elapsed_ms: f64) -> f32 {
    (1.0 - elapsed_ms / PLAYER_EXIT_MS).clamp(0.0, 1.0) as f32
}

impl OutgoingPlayer {
    pub fn finished(&self) -> bool {
        self.fast || self.since.elapsed().as_secs_f64() * 1000.0 >= PLAYER_EXIT_MS
    }

    pub fn draw(&mut self, scene: &mut Scene, size: [f32; 2]) {
        self.draw_at(scene, size, self.since.elapsed().as_secs_f64() * 1000.0);
    }

    fn draw_at(&mut self, scene: &mut Scene, size: [f32; 2], elapsed_ms: f64) {
        // lazer: ModCinema.ApplyToDrawableRuleset / ApplyToHUD, also while Player fades out.
        if self.cinema {
            return;
        }
        let alpha = if self.fast { 0.0 } else { player_exit_alpha(elapsed_ms) };
        if alpha == 0.0 {
            return;
        }
        if let Some(field) = self.field.as_mut() {
            field.player_transform(size, 1.0, alpha);
            field.draw(scene);
        }
        if let Some(hud) = self.hud.as_mut() {
            hud.player_transform(size, 1.0, alpha);
            hud.draw(scene);
        }
    }
}

#[cfg(test)]
mod transition_tests {
    use super::*;
    use crate::input::Judging;
    use crate::lazer_field::FieldView;
    use crate::lazer_hud::PlayView;
    use crate::legacy::overlay::{KeyOverlay, ModList};
    use crate::play::PlayMode;
    use osu_core::Mods;
    use std::sync::Arc;

    const WINDOW: [f32; 2] = [1280.0, 720.0];
    const CIRCLE: &[u8] = b"osu file format v14\n[General]\nMode:0\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:9\nSliderMultiplier:1.4\nSliderTickRate:1\n[TimingPoints]\n0,500,4,1,0,100,1,0\n[HitObjects]\n256,192,10000,1,0,0:0:0:0:\n";

    fn fixture(bytes: &[u8]) -> (Playfield, PlayMode) {
        let map = Arc::new(osu_core::load_playable(bytes, &Mods::none()).unwrap());
        (Playfield::new(Arc::clone(&map)), PlayMode::new(map))
    }

    fn info(time_ms: f64) -> HudInfo {
        HudInfo {
            fail_ms: None, time_ms, rate: 1.0, paused: false, fps: 240.0, frame_ms: 4.2,
            window: WINDOW, offset_ms: 0.0, offset_age_ms: None, auto: false, debug: false,
            practice: Default::default(), keys: KeyOverlay::new(), mods: ModList::default(), board: None,
        }
    }

    fn entry(elapsed: f64) -> PlayerTransform {
        let (scale, alpha) = player_entry(elapsed);
        PlayerTransform { scale, alpha }
    }

    #[test]
    fn player_entry_and_exit_use_the_lazer_schedule() {
        assert_eq!(player_entry(0.0), (0.7, 0.0));
        assert_eq!(player_entry(250.0).1, 0.0);
        let (scale, alpha) = player_entry(375.0);
        assert!((scale - 0.990625).abs() < 1e-6);
        assert_eq!(alpha, 0.5);
        assert_eq!(player_entry(500.0).1, 1.0);
        assert_eq!(player_entry(750.0), (1.0, 1.0));
        assert_eq!(player_exit_alpha(0.0), 1.0);
        assert_eq!(player_exit_alpha(125.0), 0.5);
        assert_eq!(player_exit_alpha(250.0), 0.0);
    }

    #[test]
    fn fast_mode_finishes_the_outgoing_player_at_once() {
        let normal = OutgoingPlayer { field: None, hud: None, since: Instant::now(), cinema: false, fast: false };
        assert!(!normal.finished(), "off: the 250 ms fade-out still runs");
        let fast = OutgoingPlayer { field: None, hud: None, since: Instant::now(), cinema: false, fast: true };
        assert!(fast.finished(), "on: the play does not fade out over the results screen");
    }

    #[test]
    fn player_transform_centres_even_an_offset_playfield() {
        let mut tree = Tree::new();
        let root = tree.root();
        tree.set_size(root, v2(600.0, 400.0));
        set_player_transform(&mut tree, [800.0, 600.0], [100.0, 100.0], 0.7, 0.5);
        let quad = tree.screen_space_draw_quad(root);
        assert!((quad.tl.x - 190.0).abs() < 1e-4 && (quad.tl.y - 160.0).abs() < 1e-4);
        assert!((quad.br.x - 610.0).abs() < 1e-4 && (quad.br.y - 440.0).abs() < 1e-4);
    }

    #[test]
    fn a_forced_practice_start_waits_until_the_circle_can_be_seen() {
        use crate::timed::{Button, Feeder, InputKind, TimedInput};

        let (pf, mut judge) = fixture(CIRCLE);
        let first = 9900.0;
        let hold = PracticeEntry::new(first, pf.lead_in_ms());
        assert!(!PracticeEntry::new(pf.lead_in_ms(), pf.lead_in_ms()).holding);
        judge.seek(first);
        let mut feeder = Feeder::new();
        let mut input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..Default::default() };
        assert!(hold.holding);
        // A held key during the fade must not become a new hit as the clock starts.
        for elapsed in [0.0, 100.0, 250.0, 499.0] {
            assert!(!hold.ready(entry(elapsed)));
            feeder.track_input(&mut input, InputKind::Button { button: Button::Z, down: true }, true);
            assert_eq!(judge.stats(first).combo, 0);
        }
        assert!(hold.ready(entry(500.0)));
        feeder.hold_through(&input);
        feeder.frame(&mut judge, &input, first);
        feeder.frame(&mut judge, &input, 10000.0);
        assert_eq!(judge.stats(10000.0).combo, 0);
        for down in [false, true] {
            feeder.event(&mut judge, &mut input, &TimedInput { time_ms: 10000.0, kind: InputKind::Button { button: Button::Z, down }, stamp_qpc: 0 }, true);
        }
        assert_eq!(judge.stats(10000.0).combo, 1);
    }

    #[test]
    fn cinema_keeps_the_built_player_hidden_on_results_entry() {
        let (pf, mut judge) = fixture(CIRCLE);
        let assets = crate::skin::asset_dir().unwrap();
        let mut field = LazerField::load(&assets).unwrap();
        let mut hud = LazerHud::load(&assets).unwrap();
        hud.begin_play(osu_lazer::hud::HudSkin::Argon);
        let hi = info(9900.0);
        let input = InputFrame::default();
        field.update(&mut judge, &FieldView { map: &pf.map, mesh_id_base: 0, t: hi.time_ms, window: WINDOW, origin: [0.0; 2], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
        hud.update(&mut judge, &PlayView { pf: &pf, t: hi.time_ms, input: &input, keys: &hi.keys, window: WINDOW, mods: &Mods::none(), rate: 1.0, auto: false, hold: Default::default() });
        let mut outgoing = OutgoingPlayer { field: Some(field), hud: Some(hud), since: Instant::now(), cinema: true, fast: false };
        let mut scene = Scene::new();
        outgoing.draw_at(&mut scene, WINDOW, 20.0);
        assert!(scene.is_empty());
        outgoing.cinema = false;
        outgoing.draw_at(&mut scene, WINDOW, 20.0);
        assert!(!scene.is_empty());
    }

    /// Cinema against lazer's own tree (oracle `ui-tree player --mods CN`, golden `mods-proof/ui-cn/linear.json`, 3 snapshots): lazer hides
    /// `DrawableOsuRuleset` (playfield, objects, cursor) and every `HUDOverlay` component container at alpha 0 and draws no other gameplay
    /// layer; the background is outside the Player's tree (`IgnoreUserSettings`, STRONG: `ModCinema.ApplyToPlayer`). Ours draws the picture
    /// alone, undimmed, and nothing in playfield space.
    #[test]
    fn cinema_hides_playfield_and_hud_like_the_oracle_and_leaves_the_picture_undimmed() {
        let golden = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/golden/mods-proof/ui-cn/linear.json");
        let Ok(text) = std::fs::read_to_string(&golden) else {
            assert!(std::env::var_os("OSU_RS_ALLOW_SKIP").is_some_and(|v| v == "1"), "{} is missing", golden.display());
            return;
        };
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        for snap in v["snapshots"].as_array().unwrap() {
            let nodes = snap["nodes"].as_array().unwrap();
            let of = |ty: &str| nodes.iter().filter(|n| n["type"] == ty).map(|n| n["alpha"].as_f64().unwrap()).collect::<Vec<_>>();
            assert_eq!(of("DrawableOsuRuleset"), [0.0]);
            let hud = of("HUDComponentsContainer");
            assert!(!hud.is_empty() && hud.iter().all(|a| *a == 0.0), "{hud:?}");
            assert_eq!(of("HoldForMenuButton"), [0.0]);
            assert!(nodes.iter().all(|n| !n["type"].as_str().unwrap().ends_with("BackgroundScreen") && n["type"] != "BeatmapBackground"), "lazer's background is not in the Player tree");
        }

        let (mut pf, mut judge) = fixture(CIRCLE);
        let assets = crate::skin::asset_dir().unwrap();
        let mut field = LazerField::load(&assets).unwrap();
        let mut hud = LazerHud::load(&assets).unwrap();
        hud.begin_play(osu_lazer::hud::HudSkin::Argon);
        let hi = info(9900.0);
        let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..Default::default() };
        field.update(&mut judge, &FieldView { map: &pf.map, mesh_id_base: 0, t: hi.time_ms, window: WINDOW, origin: [0.0; 2], cursor: [256.0, 192.0], left: false, right: false, in_break: false });
        hud.update(&mut judge, &PlayView { pf: &pf, t: hi.time_ms, input: &input, keys: &hi.keys, window: WINDOW, mods: &Mods::none(), rate: 1.0, auto: false, hold: Default::default() });
        let mut renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
        let sprite = renderer.add_sprite(&[255u8; 4 * 4 * 4], 4, 4, true).unwrap();
        crate::hub::set_background(Some(osu_menu::Img { id: sprite, size: [1280.0, 720.0] }));
        let assets = crate::skin::Assets::default();
        let ctx = DrawCtx { assets: &assets, judge: &judge, legacy: None };
        let trail = Trail::new();
        let mut scene = Scene::new();
        pf.cinema = true;
        compose_with_loader(&mut scene, &mut pf, hi.time_ms, &input, &trail, &hi, &ctx, Some(&mut hud), Some(&mut field), None, PlayerTransform::IDENTITY);
        // exactly the picture: no ruleset, no HUD, no cursor
        assert_eq!(scene.len(), 1);
        renderer.render(&scene).unwrap();
        let px = renderer.read_pixels().unwrap();
        // the dim setting is at its default 100 % here, which would make the picture black; Cinema ignores it
        assert_eq!(px.get_pixel(640, 360).0[..3], [255, 255, 255]);
        crate::hub::set_background(None);
    }

    #[test]
    fn visible_player_entry_finishes_updates_with_both_draw_caches_ready() {
        let (pf, mut judge) = fixture(CIRCLE);
        let assets = crate::skin::asset_dir().unwrap();
        let mut field = LazerField::load(&assets).unwrap();
        let mut hud = LazerHud::load(&assets).unwrap();
        hud.begin_play(osu_lazer::hud::HudSkin::Argon);
        let info = info(9900.0);
        let input = InputFrame::default();
        let fv = FieldView { map: &pf.map, mesh_id_base: 0, t: info.time_ms, window: WINDOW, origin: [0.0; 2], cursor: [256.0, 192.0], left: false, right: false, in_break: false };
        let hv = PlayView { pf: &pf, t: info.time_ms, input: &input, keys: &info.keys, window: WINDOW, mods: &Mods::none(), rate: 1.0, auto: false, hold: Default::default() };
        for time in [255.0, 275.0, 375.0, 550.0, 750.0] {
            let transform = entry(time);
            field.update_for_player(&mut judge, &fv, WINDOW, transform);
            hud.update_for_player(&mut judge, &hv, transform, Some(time));
            for tree in [field.tree(), hud.tree()] {
                assert!(tree.is_refreshed());
                assert_eq!(tree.node(tree.root()).alpha, transform.alpha);
                assert_eq!(tree.node(tree.root()).scale.x, transform.scale);
            }
        }
    }

    #[test]
    #[ignore = "CPU timing, run alone"]
    fn time_player_entry_draw_work() {
        use crate::lazer_flow::{Flow, LoaderAction};
        use osu_lazer::player_loader::{LoaderBeatmap, LoaderConfig, LoaderSettings};
        use std::hint::black_box;

        let assets = crate::skin::asset_dir().unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../reference/maps/repeat_sliders.osu");
        let bytes = std::fs::read(path).unwrap();
        let (pf, mut judge) = fixture(&bytes);
        let input = InputFrame::default();
        let start = pf.first_hit_ms() - 700.0;
        let mut field = LazerField::load(&assets).unwrap();
        let mut hud = LazerHud::load(&assets).unwrap();
        let mut scene = Scene::new();
        let mut reference_field = osu_ui::Emitter::new();
        let mut reference_hud = osu_ui::Emitter::new();
        let mut times = [[[0u64; 150]; 2]; 8];
        for (repeat, samples) in times.iter_mut().enumerate() {
            for old in [repeat % 2 == 0, repeat % 2 != 0] {
                field.begin_play();
                hud.begin_play(osu_lazer::hud::HudSkin::Argon);
                judge.seek(start);
                let mut flow = Flow::new(Some(assets.clone()));
                let beatmap = LoaderBeatmap { title: "Entry timing fixture".into(), artist: "Fixture".into(), difficulty_name: "Standard".into(), mapper: "Fixture".into(), ..Default::default() };
                flow.begin_loader(WINDOW, &beatmap, &LoaderSettings::default(), LoaderConfig { require_active_window: false, ..Default::default() }, None, 0.0).unwrap();
                let run = flow.loader.as_mut().unwrap();
                let mut pushed = false;
                for time in (0..=5000).step_by(10) {
                    run.set_manual_clock(f64::from(time));
                    for action in run.frame() {
                        if matches!(action, LoaderAction::Prepare) {
                            run.player_loaded();
                        }
                        pushed |= matches!(action, LoaderAction::Ready);
                    }
                    if pushed {
                        break;
                    }
                }
                assert!(pushed);
                let (mut run, push_time) = flow.take_loader().unwrap();
                let mut previous = PlayerTransform::IDENTITY;
                for (i, sample) in samples[usize::from(!old)].iter_mut().enumerate() {
                    let elapsed = f64::from(i as u32) * 4.0;
                    let player = entry(elapsed);
                    let t = start + elapsed;
                    judge.frame(t, &input);
                    let hi = info(t);
                    let fv = FieldView { map: &pf.map, mesh_id_base: 0, t, window: WINDOW, origin: [0.0; 2], cursor: [256.0, 192.0], left: false, right: false, in_break: false };
                    let hv = PlayView { pf: &pf, t, input: &input, keys: &hi.keys, window: WINDOW, mods: &Mods::none(), rate: 1.0, auto: false, hold: Default::default() };
                    let timer = Instant::now();
                    if old {
                        // The old field update reset the origin to zero, leaving the previous frame's scale and alpha in place.
                        field.update_for_player(&mut judge, &fv, [0.0; 2], previous);
                        hud.update_for_player(&mut judge, &hv, previous, None);
                        field.player_transform(WINDOW, player.scale, player.alpha);
                        hud.player_transform(WINDOW, player.scale, player.alpha);
                        hud.update_entry_fade(elapsed);
                        previous = player;
                    } else {
                        let at = player.for_tree_update();
                        field.update_for_player(&mut judge, &fv, WINDOW, at);
                        hud.update_for_player(&mut judge, &hv, at, (player.alpha > 0.0).then_some(elapsed));
                    }
                    scene.clear();
                    run.set_transition_time(push_time + elapsed);
                    run.draw_outgoing(&mut scene, WINDOW);
                    scene.set_window_space(true);
                    if old {
                        reference_field.emit(field.tree(), &mut scene, osu_ui::EmitOptions::default());
                        reference_hud.emit(hud.tree(), &mut scene, osu_ui::EmitOptions::default());
                    } else if player.alpha > 0.0 {
                        field.draw(&mut scene);
                        hud.draw(&mut scene);
                    }
                    black_box(scene.len());
                    *sample = timer.elapsed().as_nanos() as u64;
                }
            }
        }
        for (label, lo, hi) in [("0–596 ms", 0, 150), ("0–248 ms", 0, 63), ("252–596 ms", 63, 150)] {
            for (variant, label_variant) in ["before", "after"].into_iter().enumerate() {
                let mut sorted: Vec<_> = times.iter().flat_map(|run| run[variant][lo..hi].iter().copied()).collect();
                sorted.sort_unstable();
                println!("{label} {label_variant}: median {:.1} µs, p95 {:.1} µs ({} frames)", sorted[sorted.len() / 2] as f64 / 1000.0, sorted[sorted.len() * 95 / 100] as f64 / 1000.0, sorted.len());
            }
        }
    }

    #[test]
    fn file_skin_cursor_and_trail_inherit_player_entry_alpha() {
        let (mut pf, judge) = fixture(CIRCLE);
        let mut renderer = pollster::block_on(osu_render::Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
        let dir = tempfile::tempdir().unwrap();
        for name in ["cursor.png", "cursortrail.png"] {
            image::RgbaImage::from_pixel(16, 16, image::Rgba([255, 255, 255, 255])).save(dir.path().join(name)).unwrap();
        }
        let index = osu_skin::SkinIndex { lazer_version: String::new(), files_root: dir.path().into(), selected_skin_id: None, selected_skin_found: false, settings: Default::default(), skins: Vec::new() };
        let skin = osu_skin::Skin::from_folder(dir.path(), Default::default()).unwrap();
        let fallback = osu_skin::Skin::from_folder(&crate::legacy::classic_dir().unwrap(), osu_skin::SkinOptions { is_classic_default: true, ..Default::default() }).unwrap();
        let legacy = crate::legacy::load_skins(&mut renderer, skin, Some(fallback), &index).unwrap();
        let assets = crate::skin::Assets::default();
        let ctx = DrawCtx { assets: &assets, judge: &judge, legacy: Some(&legacy) };
        let t = 9900.0;
        let hi = info(t);
        let input = InputFrame { cursor: [320.0, 100.0], mouse_seen: true, ..Default::default() };
        let mut trail = Trail::new();
        trail.push(t - 25.0, [300.0, 100.0]);
        trail.push(t, input.cursor);
        let mut scene = Scene::new();
        let mut draw = |elapsed| {
            crate::drawlog::begin();
            compose_with_loader(&mut scene, &mut pf, t, &input, &trail, &hi, &ctx, None, None, None, entry(elapsed));
            crate::drawlog::end().0
        };
        assert!(!draw(250.0).iter().any(|item| item.layer.starts_with("cursor")));
        let faded = draw(375.0);
        let full = draw(750.0);
        for layer in ["cursor", "cursortrail"] {
            let full = full.iter().find(|item| item.layer == layer).unwrap();
            let faded = faded.iter().find(|item| item.layer == layer).unwrap();
            assert_eq!(faded.colour[3], full.colour[3] * 0.5);
            assert_eq!(faded.centre, entry(375.0).position(WINDOW, full.centre));
        }
    }
}

/// Trail samples of the auto cursor: one every `TRAIL_STEP_MS`, as far back as the trail lives.
const TRAIL_POINTS: usize = 22;
const TRAIL_STEP_MS: f64 = 14.0;
/// How long a hit stays on the hit error bar. lazer: BarHitErrorMeter.JudgementLine (100 ms in, 5 s out).
const ERROR_BAR_MS: f64 = 5100.0;
/// The legacy bar lines fade over 10 s. lazer: LegacyBarHitErrorMeter.JudgementLine.
const LEGACY_ERROR_BAR_MS: f64 = 10_100.0;
/// Fills `scene` (cleared first) with everything visible at map time `t`.
///
/// `lazer` is lazer's HUD when the play has one (its `update` ran for this frame): it is drawn after the playfield and the cursor
/// and the legacy HUD's skin pieces are left out; the practice read-outs go on top either way.
///
/// `field` is lazer's playfield when the play has one (its `update` ran for this frame): it draws the hit objects in place of the
/// legacy painter, which keeps the follow points (under them) and the judgements (over them).
#[allow(clippy::too_many_arguments)]
pub fn compose(scene: &mut Scene, pf: &mut Playfield, t: f64, input: &InputFrame, trail: &Trail, info: &HudInfo, ctx: &DrawCtx, lazer: Option<&mut LazerHud>, field: Option<&mut LazerField>) {
    compose_with_loader(scene, pf, t, input, trail, info, ctx, lazer, field, None, PlayerTransform::IDENTITY);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn compose_with_loader(scene: &mut Scene, pf: &mut Playfield, t: f64, input: &InputFrame, trail: &Trail, info: &HudInfo, ctx: &DrawCtx, lazer: Option<&mut LazerHud>, field: Option<&mut LazerField>, outgoing_loader: Option<&mut crate::lazer_flow::LoaderRun>, player: PlayerTransform) {
    scene.clear();
    // 100 % background dim: black behind everything. The renderer's clear colour is black for a play (no full-screen
    // quad is drawn for it, see `Renderer::set_clear_color`).
    scene.set_window_space(true);
    // hook (options/overlay): with the background dim below 100 % the map's picture shows, darkened by the dim.
    // lazer: UserDimContainer (the dim, lightened by 0.3 in break time, fades over 800 ms OutQuint).
    let break_time = pf.is_break_time(t);
    let dim = crate::break_dim::dim_level(crate::settings::dim(), crate::settings::lighten_during_breaks(), break_time);
    // lazer's container colour starts white at the play's start; the stable curve starts from its own measured intro
    let bright = if crate::settings::presentation() == crate::settings::Presentation::Lazer { pf.break_dim.brightness_from_white(t, dim, pf.lead_in_ms()) } else { pf.break_dim.brightness(t, dim) };
    // Presentation=Stable: the picture shows through the lead-in and dims as the first objects appear (measured on stable).
    // Presentation=Lazer: undimmed at the play's start, 800 ms OutQuint to the dim.
    let preempt = pf.map.objects.first().map_or(0.0, |o| o.time_preempt);
    let bright = crate::break_dim::intro_brightness(crate::settings::presentation(), bright, crate::settings::dim(), t, pf.lead_in_ms(), pf.first_hit_ms(), preempt);
    // lazer: ModCinema.ApplyToPlayer `b.IgnoreUserSettings.Value = true`: the picture is not dimmed
    let bright = if pf.cinema { 1.0 } else { bright };
    // lazer: FailAnimationContainer.Start `Background?.FadeColour(OsuColour.Gray(0.3f), 60)`: the picture's colour goes white -> grey 0.3, linearly, in 60 ms
    let bright = bright * info.fail_ms.map_or(1.0, |ms| 1.0 + (0.3 - 1.0) * (ms / 60.0).clamp(0.0, 1.0) as f32);
    if bright > 0.001
        && let Some(bg) = crate::hub::background()
    {
        let k = (info.window[0] / bg.size[0]).max(info.window[1] / bg.size[1]);
        scene.image(bg.id, [info.window[0] / 2.0, info.window[1] / 2.0], [bg.size[0] * k, bg.size[1] * k], 0.0, [bright, bright, bright, 1.0], osu_render::Blend::Alpha);
    }
    if let Some(loader) = outgoing_loader {
        loader.draw_outgoing(scene, info.window);
    }
    scene.set_window_space(false);
    crate::drawlog::space(crate::drawlog::Space::Playfield);
    if pf.cinema || player.alpha == 0.0 {
        // lazer: ModCinema hides the ruleset (it stays alive for the hit sounds), the HUD, the break overlay and the replay overlay
        return;
    }
    // lazer's playfield draws its own follow points, judgements and cursor (osu-lazer src/playfield).
    let field_drawn = match field.filter(|f| f.is_built()) {
        Some(f) => {
            f.draw(scene);
            crate::drawlog::space(crate::drawlog::Space::Playfield);
            true
        }
        None => {
            pf.build_scene(scene, t, ctx);
            // the Flashlight mod over the legacy painter's objects, under the cursor
            let in_break = break_time;
            let cursor = if input.mouse_seen { input.cursor } else { auto_cursor(pf, t) };
            if let Some(mut live) = pf.flashlight.as_mut().map(|fl| fl.take_live()) {
                pf.live_sliders(t, ctx, &mut live);
                let combo = ctx.judge.stats(t).combo;
                if let Some(fl) = pf.flashlight.as_mut() {
                    fl.update(t, cursor, combo, in_break, info.window, &live);
                    fl.put_live(live);
                    fl.draw(scene);
                }
                crate::drawlog::space(crate::drawlog::Space::Playfield);
            }
            false
        }
    };
    if ctx.legacy.is_none() && !field_drawn {
        if input.mouse_seen {
            trail.draw(scene, t, input.cursor);
            skin::cursor(scene, input.cursor);
        } else {
            // shortcut: auto cursor, with a trail sampled from its own past positions.
            let mut prev = auto_cursor(pf, t - TRAIL_POINTS as f64 * TRAIL_STEP_MS);
            for k in 1..=TRAIL_POINTS {
                let age = (TRAIL_POINTS - k) as f64 * TRAIL_STEP_MS;
                let p = auto_cursor(pf, t - age);
                skin::cursor_trail_segment(scene, prev, p, age);
                prev = p;
            }
            skin::cursor(scene, auto_cursor(pf, t));
        }
    }
    if let Some(blinds) = pf.blinds.as_mut() {
        draw_blinds(scene, blinds, t, ctx.judge.stats(t).health, info.window, field_drawn, ctx.assets.blinds_panel);
        crate::drawlog::space(crate::drawlog::Space::Playfield);
    }
    let mut errors = std::mem::take(&mut pf.errors);
    ctx.judge.hit_errors(t, if ctx.legacy.is_some() { LEGACY_ERROR_BAR_MS } else { ERROR_BAR_MS }, &mut errors);
    let data = HudData {
        stats: ctx.judge.stats(t),
        errors: &errors,
        windows: pf.hit_windows(),
        first_hit_ms: pf.first_hit_ms(),
        last_hit_ms: pf.end_ms(),
    };
    let lazer_drawn = lazer.is_some_and(|h| {
        h.draw(scene);
        h.is_built()
    });
    hud::draw(scene, info, &data, ctx.assets, ctx.legacy, lazer_drawn);
    pf.errors = errors;
    if let Some(l) = ctx.legacy {
        let (in_break, kiai) = (break_time, pf.kiai_tracking(t, ctx));
        legacy_cursor(scene, l, pf, t, input, trail, info, (in_break, kiai), player);
    }
}

/// The Blinds mod's two black boxes and four panels (lazer: `DrawableOsuBlinds`: box left, box right, grey panel left, panel left,
/// grey panel right, panel right), in window space. Without the picture only the black boxes are drawn.
fn draw_blinds(scene: &mut Scene, blinds: &mut osu_lazer::playfield::blinds::Blinds, t: f64, health: f64, window: [f32; 2], lazer_field: bool, panel: Option<skin::Sprite>) {
    let [w, h] = window;
    let at = |x: f32| if lazer_field { osu_lazer::playfield::Playfield::to_window(window, x, 0.0)[0] } else { crate::scaling::layout([w, h]).to_screen([x, 0.0])[0] };
    let l = blinds.layout(t, health, (at(0.0), at(512.0)), w);
    scene.set_window_space(true);
    crate::drawlog::space(crate::drawlog::Space::Window);
    let black = [0.0, 0.0, 0.0, 1.0];
    scene.rect([0.0, 0.0], [l.black_left_width.max(0.0), h], black);
    scene.rect([w - l.black_right_width.max(0.0), 0.0], [l.black_right_width.max(0.0), h], black);
    if let Some(sp) = panel {
        // the sprite is its picture's size in draw units (the resource store halves it); a draw unit is 1/768 of the window height
        let unit = h / 768.0;
        let (pw, ph) = (sp.size[0] / 2.0 * unit, sp.size[1] / 2.0 * unit);
        let src = [0.0, 0.0, sp.size[0], sp.size[1]];
        let grey = [0.5, 0.5, 0.5, 1.0];
        let white = [1.0, 1.0, 1.0, 1.0];
        // the left panels have `Origin = TopRight` (their x is their right edge), the right ones the default top left
        scene.sprite(sp.id, src, [l.bg_left_x - pw / 2.0, ph / 2.0], [pw, ph], 0.0, grey, osu_render::Blend::Alpha);
        scene.sprite(sp.id, src, [l.panel_left_x - pw / 2.0, ph / 2.0], [pw, ph], 0.0, white, osu_render::Blend::Alpha);
        scene.sprite(sp.id, src, [l.bg_right_x + pw / 2.0, ph / 2.0], [pw, ph], 0.0, grey, osu_render::Blend::Alpha);
        scene.sprite(sp.id, src, [l.panel_right_x + pw / 2.0, ph / 2.0], [pw, ph], 0.0, white, osu_render::Blend::Alpha);
    }
    scene.set_window_space(false);
}

/// The legacy cursor and its trail in window space, on top of everything.
/// `spew` is `(in a break, a kiai slider or spinner is tracked)`: when the skin's `star2` particles are thrown.
#[allow(clippy::too_many_arguments)]
fn legacy_cursor(scene: &mut Scene, l: &Legacy, pf: &Playfield, t: f64, input: &InputFrame, trail: &Trail, info: &HudInfo, spew: (bool, bool), player: PlayerTransform) {
    let layout = crate::scaling::layout(info.window);
    let at = |p: [f32; 2]| layout.to_screen(p);
    // lazer: Player.createOverlayComponents (the cursor proxy inherits the Player transform).
    let draw_at = |p| player.position(info.window, p);
    // Window pixels per playfield unit: the cursor, its trail and its particles are drawn in the playfield's scale.
    let unit = layout.scale;
    // lazer: the red flash of a press Alternate or Single Tap blocked (`InputBlockingMod`), over the whole cursor container
    let [r, g, b] = trail.tint(t);
    let tint = [r, g, b, player.alpha];
    let draw_unit = unit * player.scale;
    scene.set_window_space(true);
    crate::drawlog::space(crate::drawlog::Space::Window);
    let pos = if input.mouse_seen {
        l.cursor_trail(scene, draw_unit, tint, trail.points().map(|(pt, p)| (t - pt, draw_at(at(p)))));
        input.cursor
    } else {
        // shortcut: auto cursor, with a trail sampled from its own past positions.
        let pts = (0..TRAIL_POINTS).map(|k| {
            let age = k as f64 * TRAIL_STEP_MS;
            (age, draw_at(at(auto_cursor(pf, t - age))))
        });
        l.cursor_trail(scene, draw_unit, tint, pts);
        auto_cursor(pf, t)
    };
    // lazer: LegacyCursorParticles: `star2` stars from the cursor in breaks and while a kiai slider or spinner is tracked.
    if l.star.is_some() {
        let mut stars = trail.stars();
        stars.set_unit(unit);
        stars.update(t, at(pos), input.z || input.mouse_left, input.x || input.mouse_right, spew.0, spew.1);
        l.cursor_stars(scene, draw_unit, tint, stars.alive(t).map(|(p, s, a, alpha)| (draw_at(p), s, a, alpha)));
    }
    let map_scale = pf.map.objects.first().map_or(0.5, |o| o.scale);
    l.cursor(scene, draw_at(at(pos)), [t, pf.lead_in_ms().min(0.0)], info.keys.cursor.scale(t), map_scale, draw_unit, tint);
    crate::drawlog::clear();
    scene.set_window_space(false);
}

#[cfg(test)]
mod tests {
    use osu_render::Layout;

    /// The legacy cursor, its trail and particles are drawn at the playfield's scale: 1.6 * min(w/1024, h/768).
    /// lazer: OsuPlayfieldAdjustmentContainer (the cursor is a child of the playfield).
    #[test]
    fn cursor_unit_is_the_playfield_scale() {
        let u = Layout::for_window(1920.0, 1080.0).scale;
        assert!((u - 1.6 * 1080.0 / 768.0).abs() < 1e-4, "{u}");
        let u = Layout::for_window(1024.0, 768.0).scale;
        assert!((u - 1.6).abs() < 1e-4, "{u}");
    }
}
