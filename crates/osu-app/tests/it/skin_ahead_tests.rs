//! What a play loads behind the loader (`app/skin_ahead.rs`): the same picture as a play that loads at its start, and nothing left over
//! when the loader is left or the play wants something else. A module of `app.rs`, so it reads the kit's private fields.

use super::*;
use crate::legacy::beatmap::MapSkin;
use crate::settings::Presentation;
use crate::sounds::make_plan;

fn map_file() -> &'static [u8] {
    crate::reference_file("maps/stacks.osu")
}
const WHOLE: usize = 100_000;

fn asset(dir: &str) -> String {
    let p = crate::manifest_dir().join("../../.assets").join(dir);
    assert!(p.is_dir(), "{} is missing", p.display());
    p.to_string_lossy().into_owned()
}

fn renderer() -> Renderer {
    pollster::block_on(Renderer::new_offscreen(640, 360, Default::default())).unwrap()
}

fn look(presentation: Presentation) {
    crate::settings::update_live(|s| {
        s.presentation = presentation;
        s.fast_mode = true;
        s.show_fps = false; // (it counts real time)
    });
}

/// A play from the menu, as the loader holds it.
fn app(skin: &str) -> App {
    let (mut app, _) = resume_tests::test_app_with_map(map_file());
    app.args.skin = Some(skin.to_string());
    app.from_menu = true;
    app.music.pending = Some(PendingMusic { music: AudioEngine::decode_virtual_music(60_000.0, 0.0, None), audio_first: app.lead_in, rate: 1.0, mode: SpeedMode::PreservePitch, switch_exclusive: false });
    app
}

/// A kit as song select leaves it: lazer's own files are read (in a fixed order here) and uploaded; under the stable look its pictures.
fn kit(r: &mut Renderer) -> Kit {
    let mut kit = Kit::default();
    if crate::settings::presentation() == Presentation::Lazer {
        kit.preload_lazer_hud();
        kit.load_lazer_hud();
        kit.preload_lazer_field();
        kit.load_lazer_field();
        kit.prewarm_loader_atlas(r);
        while kit.text_upload.is_some() || !kit.uploaded() {
            kit.prewarm_loader_atlas(r);
        }
    } else {
        assert!(crate::ui_assets::aller().is_some(), "the menus' font is read");
        kit.ui = Some(UiAssets::load(r));
    }
    kit
}

/// The loader shows until everything is loaded, for `frames` redraws at most; gives how many it took.
fn load(app: &mut App, kit: &mut Kit, r: &mut Renderer, frames: usize) -> usize {
    app.start_skin_ahead(kit);
    let started = Instant::now();
    let lazer = crate::settings::presentation() == Presentation::Lazer;
    let mut steps = Vec::new();
    for frame in 0..frames {
        if if lazer { kit.skin_ahead.is_none() && app.built.warmed_for.is_some() } else { kit.skin_read() } {
            steps.sort_by(f64::total_cmp);
            println!("{frame} loader frames, the longest {:.1?} ms", &steps[steps.len().saturating_sub(4)..]);
            return frame;
        }
        let step = Instant::now();
        kit.step_skin_ahead(r, Some(step + Duration::from_millis(2)));
        app.warm_first_frame(kit, r);
        r.release_dropped_ui_images(); // (the loader's own frame does this first)
        steps.push(step.elapsed().as_secs_f64() * 1e3);
        std::thread::sleep(Duration::from_millis(1));
        assert!(started.elapsed() < Duration::from_secs(60), "the skin never arrives");
    }
    frames
}

/// Attaches and draws the play at a few times, everything on play time as in an offscreen picture.
fn play(app: &mut App, kit: &mut Kit, r: Renderer) -> Vec<u8> {
    let mb = |r: &Renderer| r.image_memory().bytes >> 20;
    let (before, started) = (mb(&r), Instant::now());
    app.attach(None, r, kit).expect("attaches");
    let attached = started.elapsed();
    // the background is decoded on a thread of its own: every way of loading is compared with it in place
    while app.backdrop.decoding.is_some() {
        assert!(started.elapsed() < Duration::from_secs(60), "the background never arrives");
        let mut r = app.renderer.take().unwrap();
        app.upload_background(&mut r);
        app.renderer = Some(r);
        std::thread::sleep(Duration::from_millis(1));
    }
    app.audio.pause();
    app.from_menu = false; // (the HUD of a play from the menu fades in on real time)
    if let Some(h) = app.lazer_hud.as_mut() { h.set_pp_sync(true) }
    if let Some(f) = app.lazer_field.as_mut() { f.set_trail_on_play_time(true) }
    let (mut shots, mut frames) = (Vec::new(), Vec::new());
    for (i, t) in [app.lead_in, 600.0, 1400.0, 2200.0].into_iter().enumerate() {
        app.audio.seek(t);
        let started = Instant::now();
        // the dim and the HUD's entry run on the screen's clock (`Player.OnEntering`): each picture is taken after they have ended
        app.start = started - Duration::from_secs(10 * (i as u64 + 1));
        app.frame();
        frames.push(started.elapsed().as_secs_f64() * 1e3);
        shots.extend(app.renderer.as_mut().unwrap().read_pixels().unwrap().into_raw());
    }
    println!("attach {:.1} ms, frames {frames:.1?} ms, image pages {before} -> {} MB", attached.as_secs_f64() * 1e3, mb(app.renderer.as_ref().unwrap()));
    shots
}

const CASE: &str = "OSU_RS_SKIN_AHEAD_CASE";

/// Runs `test` of this file in a process of its own with `case`, and gives what it printed (errors last). These tests need one: they change the
/// settings and count every picture of the process, and a picture's place in the UI atlas depends on every picture registered before it.
fn run_alone(test: &str, case: &str) -> String {
    let name = format!("{}::{test}", module_path!().split_once("::").unwrap().1);
    let done = std::process::Command::new(std::env::current_exe().unwrap()).args(["--exact", &name, "--nocapture"]).env(CASE, case).output().unwrap();
    let said = format!("{}\n{}", String::from_utf8_lossy(&done.stdout), String::from_utf8_lossy(&done.stderr));
    assert!(done.status.success() && said.contains("1 passed"), "{case}: {said}");
    said
}

fn case(case: &str) {
    let [presentation, skin, how, out] = case.split('|').collect::<Vec<_>>()[..] else { panic!("{case}") };
    look(if presentation == "Lazer" { Presentation::Lazer } else { Presentation::Stable });
    let mut r = renderer();
    let (mut kit, mut app) = (kit(&mut r), app(skin));
    if how != "plain" {
        let frames = how.parse().unwrap_or(WHOLE);
        let used = load(&mut app, &mut kit, &mut r, frames);
        assert_eq!(kit.skin.is_some() && kit.skin_ahead.is_none(), frames == WHOLE && presentation == "Lazer", "{used} loader frames");
    }
    if how == "changed" {
        // a setting changed on the loader: what was built with the old one is built again
        crate::settings::update_live(|s| s.master = 0.31);
    }
    let shots = play(&mut app, &mut kit, r);
    assert!(kit.skin_ahead.is_none() && kit.loads_stale.is_empty());
    std::fs::write(out, shots).unwrap();
}

/// Loaded behind the loader (whole, whole with a setting changed after, cut off after a few frames, or only just begun when the play
/// attaches) or at the play's start: the same pixels.
#[test]
fn a_play_loaded_behind_the_loader_draws_the_same_pixels() {
    if let Ok(c) = std::env::var(CASE) {
        return case(&c);
    }
    let dir = tempfile::tempdir().unwrap();
    let (classic, spinner) = (asset("lazer-classic"), asset("test-skins/old-spinner"));
    for (presentation, skin) in [("Lazer", classic.as_str()), ("Lazer", &spinner), ("Lazer", "argon"), ("Stable", &classic), ("Stable", &spinner)] {
        let run = |how: &str| {
            let out = dir.path().join(how);
            let said = run_alone("a_play_loaded_behind_the_loader_draws_the_same_pixels", &format!("{presentation}|{skin}|{how}|{}", out.display()));
            println!("{presentation} {how}: {}", said.lines().filter(|l| l.contains("loader frames") || l.starts_with("attach ")).collect::<Vec<_>>().join(", "));
            std::fs::read(out).unwrap()
        };
        let plain = run("plain");
        assert!(plain.chunks(640 * 360 * 4).skip(1).all(|shot| shot.chunks(4).any(|p| p[..3] != [0, 0, 0])), "the play draws something");
        // Argon has no files to read, so nothing to cut off; and its cursor does not spin. (A file skin's starts its turn where the
        // playfield's clock stands, so building it a second time shows it at another angle, as in every play but a session's first.)
        for how in if skin == "argon" { ["whole", "changed"].as_slice() } else { &["whole", "6", "0"] } {
            let differ = plain.chunks(4).zip(run(how).chunks(4)).filter(|(a, b)| a != b).count();
            assert_eq!(differ, 0, "{presentation} {skin}, {how}");
        }
    }
}

/// The frames of a play make no picture the loader has not: each would be uploaded in the frame that first shows it.
#[test]
fn a_play_behind_the_loader_makes_no_picture_in_its_frames() {
    if std::env::var_os(CASE).is_none() {
        run_alone("a_play_behind_the_loader_makes_no_picture_in_its_frames", "alone");
        return;
    }
    look(Presentation::Lazer);
    let mut r = renderer();
    let (mut kit, mut app) = (kit(&mut r), app(&asset("lazer-classic")));
    load(&mut app, &mut kit, &mut r, WHOLE);
    r.release_dropped_ui_images();
    let (pictures, places) = (osu_render::ui_registry_stats().0, osu_render::ui_places_taken());
    play(&mut app, &mut kit, r);
    assert_eq!((osu_render::ui_registry_stats().0, osu_render::ui_places_taken()), (pictures, places));
}

/// Pictures on the renderer's image pages, and UI pictures alive. A dropped read ends on its thread, so the second is asked again
/// until it is `want`.
fn held(r: &mut Renderer, want: Option<(u32, usize)>) -> (u32, usize) {
    let started = Instant::now();
    loop {
        r.release_dropped_ui_images();
        let now = (r.image_memory().images, osu_render::ui_registry_stats().0);
        if want.is_none_or(|w| w == now) || started.elapsed() > Duration::from_secs(5) {
            return now;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Back on the loader, at any point of the load, over and over: no picture stays that a play of the next skin does not have, and that
/// play gets its own skin.
#[test]
fn leaving_the_loader_leaves_nothing_behind() {
    if std::env::var_os(CASE).is_none() {
        run_alone("leaving_the_loader_leaves_nothing_behind", "alone");
        return;
    }
    for presentation in [Presentation::Lazer, Presentation::Stable] {
        look(presentation);
        let (a, b) = (asset("lazer-classic"), asset("test-skins/old-spinner"));
        let mut r = renderer();
        let mut kit = kit(&mut r);
        load(&mut app(&b), &mut kit, &mut r, WHOLE);
        kit.loader_left(&mut r);
        let want = held(&mut r, None);
        for frames in [0, 1, 4, 9, WHOLE] {
            load(&mut app(&a), &mut kit, &mut r, frames);
            kit.loader_left(&mut r);
            assert!(kit.skin_ahead.is_none() && kit.loads_stale.is_empty() && kit.skin_stale.is_empty() && kit.skin_opened.is_none());
            assert!(kit.lazer_field.as_ref().is_none_or(|f| !f.is_built()) && kit.lazer_hud.as_ref().is_none_or(|h| !h.is_built()), "nothing of the play stays built");
            load(&mut app(&b), &mut kit, &mut r, WHOLE);
            kit.loader_left(&mut r);
            assert_eq!(kit.skin_for.as_deref(), (presentation == Presentation::Lazer).then_some(b.as_str()), "the stable look uploads at the play's start");
            assert_eq!(held(&mut r, Some(want)), want, "{presentation:?}: left after {frames} frames");
        }
    }
    look(Presentation::Lazer);
}

/// The next play with the same file skin: the loader opens the skin again and builds the HUD and playfield from the pictures the kit
/// has, so nothing is reported missing, read again or built at the play's start.
#[test]
fn a_second_play_with_the_same_file_skin_is_built_behind_the_loader() {
    if std::env::var_os(CASE).is_none() {
        let said = run_alone("a_second_play_with_the_same_file_skin_is_built_behind_the_loader", "alone");
        assert!(!said.contains("is not available"), "{said}");
        return;
    }
    look(Presentation::Lazer);
    let skin = asset("test-skins/old-spinner");
    let mut r = renderer();
    let mut kit = kit(&mut r);
    let mut first = None;
    for round in 0..3 {
        let mut app = app(&skin);
        load(&mut app, &mut kit, &mut r, WHOLE);
        assert_eq!(app.built.warmed_for.as_ref().map(|w| w.1), Some(r.size()), "play {round}: built, not given up");
        assert!(kit.lazer_hud.as_ref().is_some_and(|h| h.is_built() && h.skin() == osu_lazer::hud::HudSkin::Legacy), "play {round}: the skin's HUD");
        assert!(kit.lazer_field.as_ref().is_some_and(|f| f.is_built()), "play {round}: the skin's playfield");
        app.attach(None, r, &mut kit).unwrap();
        assert!(app.lazer_hud.as_ref().is_some_and(|h| h.is_built()) && app.lazer_field.as_ref().is_some_and(|f| f.is_built()), "play {round}: used as built");
        assert!(kit.skin_opened.is_none(), "play {round}: the opened skin goes with the attach");
        assert!(app.overlays.ahead.is_some() && app.overlays.menus.is_none(), "play {round}: the pause and fail overlays wait");
        assert!(app.lazer_overlays() && app.overlays.menus.is_some() && app.overlays.ahead.is_none(), "play {round}: and are the ones shown");
        // (what `detach` does, which needs a window)
        osu_render::restore_font_pages();
        r = app.renderer.take().unwrap();
        kit.assets = Some(std::mem::take(&mut app.assets));
        kit.skin = Some(app.legacy.take());
        kit.lazer_hud = app.lazer_hud.take().map(|mut h| { h.end_play(); h });
        kit.lazer_field = app.lazer_field.take().map(|mut f| { f.end_play(); f });
        drop(app);
        let now = held(&mut r, first);
        assert_eq!(now, *first.get_or_insert(now), "play {round}: the same pictures, none twice");
    }
}

/// The play that attaches decides: a skin, a map skin (the beatmap toggles) or a look that is not what was loaded behind the loader is
/// dropped, and the play loads its own.
#[test]
fn a_play_that_wants_something_else_loads_its_own() {
    if std::env::var_os(CASE).is_none() {
        run_alone("a_play_that_wants_something_else_loads_its_own", "alone");
        return;
    }
    look(Presentation::Lazer);
    let (a, b) = (asset("lazer-classic"), asset("test-skins/old-spinner"));
    let circle = std::fs::read(std::path::Path::new(&a).join("hitcircle@2x.png")).or_else(|_| std::fs::read(std::path::Path::new(&a).join("hitcircle.png"))).unwrap();
    let map_skin = Arc::new(MapSkin::read(map_file(), &["hitcircle.png".to_string()], &|_| Some(circle.clone()), true, true).unwrap());
    let attach = |loaded: App, wanted: &mut App, frames: usize, change: &dyn Fn()| {
        let mut r = renderer();
        let mut kit = kit(&mut r);
        let mut loaded = loaded;
        load(&mut loaded, &mut kit, &mut r, frames);
        change();
        wanted.attach(None, r, &mut kit).unwrap();
        assert!(kit.skin_ahead.is_none() && kit.loads_stale.is_empty() && kit.skin_stale.is_empty());
        let built = wanted.lazer_field.as_ref().is_some_and(|f| f.is_built());
        (kit.skin_for.clone(), wanted.legacy.as_ref().map(|l| (l.name.clone(), l.scope, l.uploaded)), wanted.renderer.as_ref().unwrap().image_memory().images, built)
    };
    let mut want = app(&b);
    let plain = attach(app(&b), &mut want, 0, &|| {});
    for frames in [0, 3, WHOLE] {
        assert_eq!(attach(app(&a), &mut app(&b), frames, &|| {}), plain, "another skin, {frames} frames");
        let mut with_map = app(&b);
        with_map.map_info.skin = Some(Arc::clone(&map_skin));
        assert_eq!(attach(with_map, &mut app(&b), frames, &|| {}), plain, "the map's skin turned off, {frames} frames");
        // the same skin for another play (other mods, speed or difficulty): the pictures serve it, the built HUD and playfield do not
        assert_eq!(attach(app(&b), &mut app(&b), frames, &|| {}), plain, "another play, {frames} frames");
    }
    let mut with_map = app(&b);
    with_map.map_info.skin = Some(map_skin);
    let on = attach(app(&b), &mut with_map, WHOLE, &|| {});
    assert_ne!(on.0, plain.0, "the map's skin turned on is another chain");
    let stable = attach(app(&b), &mut app(&b), WHOLE, &|| look(Presentation::Stable));
    assert_eq!(stable.1.unwrap().1, crate::legacy::LoadScope::ALL, "the stable look has every picture");
    look(Presentation::Lazer);
}

/// Hit sounds decoded on the thread are the ones the window thread decodes, bad files are reported the same, and the skin's are not
/// decoded twice.
#[test]
fn hit_sounds_decoded_ahead_load_the_same() {
    let osu = crate::reference_file("maps/stacks.osu");
    let map = osu_core::load_playable(osu, &Mods::none()).unwrap();
    let plan = Arc::new(make_plan(&map, Some(&asset("test-skins/sound-lookup")), &AudioSettings::default(), osu, None, false).unwrap());
    let run = |ahead: bool| {
        let (audio, _device) = AudioEngine::new_fake(Default::default(), Default::default());
        let mut cache = crate::session::SampleCache::default();
        let mut out = Vec::new();
        for _ in 0..2 {
            let started = Instant::now();
            let decoded = if ahead { SoundPlayer::decode_ahead(&audio, Arc::clone(&plan), &cache, Some("s")).unwrap().join() } else { Vec::new() };
            let waiting = decoded.iter().flatten().count();
            assert_eq!(audio.sample_count(), cache.kept(), "decoding leaves the engine alone");
            let (player, report, reused) = SoundPlayer::load_cached(&audio, Arc::clone(&plan), &mut cache, Some("s"), decoded).unwrap();
            println!("ahead {ahead}: {} files after {:.1} ms, loaded in {:.1} ms", report.files, started.elapsed().as_secs_f64() * 1e3, report.ms);
            assert!(!ahead || waiting + reused == report.files, "{waiting} decoded and {reused} kept of {}", report.files);
            out.push((report.files, report.undecodable, reused, audio.sample_count(), player.sample_lengths(&audio, &map)));
        }
        out
    };
    let plain = run(false);
    assert!(plain[0].0 > 0 && plain[1].2 > 0 && !plain[0].4.is_empty(), "{plain:?}");
    assert_eq!(run(true), plain);
}

/// The map's picture and the frame buffers of its fade are on the renderer before the play attaches: no frame of the play makes any. They
/// go when the loader is left, and to the play that replaces this one.
#[test]
fn the_background_is_ready_before_the_play_and_goes_with_it() {
    if std::env::var_os(CASE).is_none() {
        run_alone("the_background_is_ready_before_the_play_and_goes_with_it", "alone");
        return;
    }
    look(Presentation::Lazer);
    crate::settings::update_live(|s| (s.dim, s.blur) = (0.5, 0.0));
    let held = |r: &mut Renderer| {
        for _ in 0..16 { r.render(&Scene::new()).unwrap(); }
        osu_render::gpu_memory()
    };
    let mut r = renderer();
    let mut kit = kit(&mut r);
    let none = held(&mut r);
    let behind = |kit: &mut Kit, r: &mut Renderer| {
        let mut app = app("argon");
        load(&mut app, kit, r, WHOLE);
        while app.backdrop.decoding.is_some() { app.warm_first_frame(kit, r) }
        let now = held(r);
        assert!(app.pf.background.is_some() && now.pictures > none.pictures && now.frame_buffers > none.frame_buffers);
        app
    };
    behind(&mut kit, &mut r).abandon(&mut kit);
    kit.loader_left(&mut r);
    let left = held(&mut r);
    assert_eq!((left.pictures, left.frame_buffers), (none.pictures, none.frame_buffers), "nothing stays when the loader is left");

    let (mut old, mut play) = (behind(&mut kit, &mut r), app("argon"));
    old.abandon_keeping_samples(&mut kit, &mut play);
    play.attach(None, r, &mut kit).unwrap();
    // (the loader's blur, without a loader)
    let (background, r) = (play.pf.background.as_mut().expect("no second decode"), play.renderer.as_mut().unwrap());
    background.begin(r, 15.0, 0.0, false);
    let mut last = held(r);
    let mut draw = |play: &mut App| {
        play.frame();
        let now = osu_render::gpu_memory();
        assert!(now.pictures == last.pictures && now.frame_buffers <= last.frame_buffers, "a frame made {now:?} from {last:?}");
        last = now;
    };
    // The fade starts on the first draw. Sample it at the deadline even on a slow software adapter.
    draw(&mut play);
    let started = Instant::now();
    while started.elapsed() < Duration::from_millis(1200) {
        draw(&mut play);
    }
    draw(&mut play);
    assert_eq!(play.pf.background.as_ref().unwrap().reserved, None, "the fade must end its reservation");
    // Buffered textures retire by frame count (one per step), independently of the fade clock.
    // Use the same 16 frames as the baseline above, checking every frame for new allocations.
    for _ in 0..16 { draw(&mut play); }
    assert_eq!(last.frame_buffers, none.frame_buffers, "the fade is over");
    // a window resized in the fade: what was made ahead for its old size goes
    let begin = |play: &mut App| play.pf.background.as_mut().unwrap().begin(play.renderer.as_mut().unwrap(), 15.0, 0.0, false);
    begin(&mut play);
    play.frame();
    let reserved = |play: &App| play.pf.background.as_ref().unwrap().reserved;
    assert_eq!(reserved(&play), Some((640, 360)));
    play.renderer.as_mut().unwrap().resize(800, 450);
    play.frame();
    assert_eq!(reserved(&play), None);
}

/// The loader does not push a play whose picture is still being decoded, in fast mode either, and does once it is up or is known to be
/// missing or broken.
#[test]
fn the_loader_waits_for_the_background_and_not_for_a_broken_one() {
    if std::env::var_os(CASE).is_none() {
        run_alone("the_loader_waits_for_the_background_and_not_for_a_broken_one", "alone");
        return;
    }
    look(Presentation::Lazer);
    let dir = tempfile::tempdir().unwrap();
    let lib = Arc::new(osu_library::Library::open(None, dir.path()).unwrap());
    let args = crate::args::parse(std::iter::empty()).unwrap();
    let mut list = crate::screen_flow::StableMenu::new(Arc::clone(&lib));
    let mut menu = crate::menu_screen::MenuApp::new(&lib, &mut list, args.mods, &args, None, None, None);
    let mut kit = Kit::default();
    menu.renderer = Some(renderer());
    for (sent, shown) in [(Some(Some(vec![255; 1280 * 720 * 4])), true), (Some(None), false), (None, false)] {
        let mut play = app("argon");
        let (tx, rx) = std::sync::mpsc::channel();
        play.backdrop.decoding = Some(rx);
        // (both loaders are told by the same call; this one says whether it was)
        menu.stable_loader = Some(crate::stable_main::StableLoader::new(Instant::now(), String::new(), true));
        let mut ready = |play: &mut App| {
            menu.load_behind_loader(&mut kit, Some(play));
            menu.stable_loader.as_ref().unwrap().ready(Instant::now(), true)
        };
        for _ in 0..5 { assert!(!ready(&mut play), "still decoding") }
        // `None`: the decoder ends without an answer
        if let Some(px) = sent { tx.send(px).unwrap() }
        drop(tx);
        assert!(ready(&mut play), "the frame that has the answer");
        assert_eq!(play.pf.background.is_some(), shown);
    }
}

/// Once the loader is off the screen the menu logo's texture goes with that frame and the loader a part a frame after it.
#[test]
fn the_loader_is_freed_over_several_frames() {
    if std::env::var_os(CASE).is_none() {
        run_alone("the_loader_is_freed_over_several_frames", "alone");
        return;
    }
    look(Presentation::Lazer);
    crate::settings::update_live(|s| s.fast_mode = false);
    use osu_lazer::player_loader::{LoaderBeatmap, LoaderConfig, LoaderSettings};
    let mut flow = crate::lazer_flow::Flow::new(crate::skin::asset_dir());
    flow.begin_loader([640.0, 360.0], &LoaderBeatmap::default(), &LoaderSettings::default(), LoaderConfig::default(), None, 0.7).unwrap();
    let mut play = app("argon");
    play.attach(None, renderer(), &mut Kit::default()).unwrap();
    play.retain_loader(flow.loader.take().map(|run| (run, 0.0)), 0);
    play.start = Instant::now();
    play.frame();
    assert!(play.entry.outgoing.is_some() && play.entry.unused.is_none(), "it fades out first");
    let logo = osu_ui::texture::TextureStore::new(crate::skin::asset_dir().unwrap(), "resources", 2.0).get("Menu/logo").expect("the menu logo").image();
    let on_gpu = |play: &mut App| play.renderer.as_mut().unwrap().ui_image_place(logo).is_some();
    play.renderer.as_mut().unwrap().prewarm_ui_images(&[logo]);
    assert!(on_gpu(&mut play));
    play.start -= Duration::from_millis(700);
    play.frame();
    assert!(play.entry.outgoing.is_none() && play.entry.unused.is_some() && !on_gpu(&mut play), "the logo goes, the loader is still whole");
    let mut frames = 0;
    while play.entry.unused.is_some() {
        play.frame();
        frames += 1;
    }
    assert!((3..12).contains(&frames), "{frames} frames");
}

/// Retry on the pause overlay, over and over: the HUD and playfield that fade out over the loader serve the next play, so nothing is read
/// again (lazer's own pictures would stay for the run) and no page of the UI atlas is added. The loader left, and a play started without
/// one, in the middle of the fade give them back too.
#[test]
fn retries_from_the_pause_overlay_add_no_picture() {
    use crate::menu_screen::tests as menus;
    let Ok(case) = std::env::var(CASE) else {
        for how in ["fades", "fast"] {
            println!("{how}: {}", run_alone("retries_from_the_pause_overlay_add_no_picture", how).lines().filter(|l| l.starts_with("after ")).collect::<Vec<_>>().join("\n"));
        }
        return;
    };
    let skin = asset("test-skins/old-spinner");
    // Ends the play on its pause overlay as `Game::settle` does (`App::detach` needs a window).
    let end = |app: &mut App, kit: &mut Kit| {
        assert!(app.lazer_overlays(), "the pause overlay is built");
        (app.screen, app.end) = (PlayPhase::Pause, PlayEnd::Retry);
        assert!(app.exits_with_overlay());
        let outgoing = app.take_outgoing_player();
        assert!(outgoing.hud.is_some() && outgoing.field.is_some(), "both fade out with the play");
        osu_render::restore_font_pages();
        kit.assets = Some(std::mem::take(&mut app.assets));
        kit.skin = Some(app.legacy.take());
        (app.renderer.take().unwrap(), outgoing)
    };
    menus::with_play_on_screen(|menu| {
        look(Presentation::Lazer);
        crate::settings::update_live(|s| s.fast_mode = case == "fast");
        let mut r = menu.renderer.take().unwrap();
        let mut kit = kit(&mut r);
        kit.audio = Some(Rc::new(AudioEngine::new_fake(Default::default(), Default::default()).0));
        // The loader's frames until the play is ready to be pushed; whether one passed while the play before still faded.
        let frames = |menu: &mut crate::menu_screen::MenuApp, kit: &mut Kit, next: &mut App| {
            let (started, mut faded) = (Instant::now(), false);
            while next.built.warmed_for.is_none() {
                assert!(started.elapsed() < Duration::from_secs(60), "the play never loads");
                if let Some(player) = menu.take_finished_player() { kit.reuse_player(player) }
                menu.load_behind_loader(kit, Some(next));
                if menu.outgoing_player.is_some() {
                    faded = true;
                    assert!(kit.lazer_hud_parts.is_none() && kit.lazer_field_parts.is_none(), "nothing is read while the play fades out");
                    assert!(next.built.warmed_for.is_none() && kit.lazer_hud.is_none(), "the play waits for its drawables");
                }
                menu.renderer.as_mut().unwrap().release_dropped_ui_images();
                std::thread::sleep(Duration::from_millis(1));
            }
            faded
        };
        let count = |r: &mut Renderer, what: &str| {
            r.release_dropped_ui_images();
            let now = (osu_render::ui_places_taken(), r.ui_atlas_counts());
            println!("after {what}: {} atlas places taken, {} pages, {} own textures, {:.1} MB", now.0, now.1.0, now.1.1, osu_render::gpu_memory().ui_pages as f64 / 1048576.0);
            now
        };
        let mut play = app(&skin);
        load(&mut play, &mut kit, &mut r, WHOLE);
        play.attach(None, r, &mut kit).unwrap();
        count(play.renderer.as_mut().unwrap(), "the first play");
        let mut first = None;
        let mut counts = Vec::new();
        for retry in 1..=5 {
            let (r, outgoing) = end(&mut play, &mut kit);
            menus::retry_from_overlay(menu, r, &mut kit, outgoing);
            let mut next = app(&skin);
            next.start_skin_ahead(&mut kit);
            assert_eq!(frames(menu, &mut kit, &mut next), case == "fades", "fast mode has no fade");
            menus::loader_ends(menu, &mut kit, true);
            next.attach(None, menu.renderer.take().unwrap(), &mut kit).unwrap();
            play = next;
            let now = count(play.renderer.as_mut().unwrap(), &format!("retry {retry}"));
            first.get_or_insert(now);
            counts.push(now);
        }
        let first = first.unwrap();
        assert!(counts.iter().all(|c| *c == first), "every retry keeps the pictures of the first: {counts:?}");

        // Back on the loader in the middle of the fade, and the map picked again before the fade is over.
        let (r, outgoing) = end(&mut play, &mut kit);
        menus::retry_from_overlay(menu, r, &mut kit, outgoing);
        let mut dropped = app(&skin);
        dropped.start_skin_ahead(&mut kit);
        menu.load_behind_loader(&mut kit, Some(&mut dropped));
        menus::loader_ends(menu, &mut kit, false);
        assert!(menu.outgoing_player.is_some(), "the play goes on fading over song select");
        menus::pick_again(menu);
        let mut next = app(&skin);
        next.start_skin_ahead(&mut kit);
        frames(menu, &mut kit, &mut next);
        menus::loader_ends(menu, &mut kit, true);
        next.attach(None, menu.renderer.take().unwrap(), &mut kit).unwrap();
        assert_eq!(count(next.renderer.as_mut().unwrap(), "a loader left in the fade"), first);

        // A play that starts at once (no loader could be built) while the one before it fades.
        let (r, outgoing) = end(&mut next, &mut kit);
        menus::retry_from_overlay(menu, r, &mut kit, outgoing);
        kit.reuse_player(menu.reclaim_player().expect("the fade is not over"));
        let mut last = app(&skin);
        last.attach(None, menu.renderer.take().unwrap(), &mut kit).unwrap();
        assert_eq!(count(last.renderer.as_mut().unwrap(), "a play started in the fade"), first);
    });
}
