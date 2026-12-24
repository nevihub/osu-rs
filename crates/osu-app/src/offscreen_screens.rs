//! Pictures of lazer's screens with no window: `osu-app --mute --screen main-menu|song-select|mod-select|player-loader|results --osu <map>
//! --png-dir <dir> --times a,b,c [--size WxH] [--scores N]`.
//!
//! The same screens as the window, stepped every 4 ms from a frozen load clock like the oracle.
//! See tools/video-compare/README.md for differences in music, score loading and random triangles.

use crate::args::Args;
use crate::lazer_flow::Flow;
use crate::lazer_menu::LazerMenu;
use crate::lazer_select::{self, LazerSelect};
use osu_library::{DifficultyRef, Library, SetId};
use osu_lazer::main_menu::{BeatSource, background::NEXT_DELAY_MS};
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The oracle's frame length (`--step-ms 4`).
const STEP_MS: f64 = 4.0;

/// The made-up local scores of the oracle's `--scores`: (name, rank, score, combo, accuracy, mods, misses, age in ms).
type OracleScore = (&'static str, &'static str, u64, u32, f64, &'static str, u32, f64);
const ORACLE_SCORES: [OracleScore; 3] = [
    ("oracle", "S", 1_234_567, 321, 0.9812, "HDDT", 0, 3.5 * 86_400_000.0),
    ("Second Player", "A", 987_654, 280, 0.9423, "", 1, 2.5 * 3_600_000.0),
    ("Third", "B", 654_321, 150, 0.8765, "HDHRDTFL", 2, 200.0 * 86_400_000.0),
];

/// A library with the one map of `osu` in it, imported from an `.osz` made in `dir` (the oracle imports its map the same way).
fn one_map_library(osu: &Path, dir: &Path) -> Result<Arc<Library>, String> {
    // `OSU_RS_EXTRA_MAPS=<folder>`: every other `.osu` in it becomes a set of its own after `--osu`'s (a full list for pictures)
    let mut files = vec![osu.to_path_buf()];
    if let Some(extra) = std::env::var_os("OSU_RS_EXTRA_MAPS") {
        let mut more: Vec<PathBuf> = std::fs::read_dir(extra).map_err(|e| e.to_string())?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "osu") && p.file_name() != osu.file_name()).collect();
        more.sort();
        files.extend(more);
    }
    let mut lib = Library::open(None, &dir.join("songs")).map_err(|e| e.to_string())?;
    for (i, file) in files.iter().enumerate() {
        let bytes = std::fs::read(file).map_err(|e| format!("cannot read {}: {e}", file.display()))?;
        let osz = dir.join(if i == 0 { "map.osz".to_string() } else { format!("map{i}.osz") });
        let mut z = zip::ZipWriter::new(std::fs::File::create(&osz).map_err(|e| e.to_string())?);
        z.start_file("map.osu", zip::write::SimpleFileOptions::default()).map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut z, &bytes).map_err(|e| e.to_string())?;
        z.finish().map_err(|e| e.to_string())?;
        lib.import_osz(&osz).map_err(|e| e.to_string())?;
    }
    Ok(Arc::new(lib))
}

/// lazer's default background (`Textures/Backgrounds/bg1`) as straight RGBA.
fn default_picture(assets: &Path) -> Result<(Vec<u8>, [u32; 2]), String> {
    let p = assets.join("Textures.Backgrounds.bg1.jpg");
    let img = image::open(&p).map_err(|e| format!("cannot read {}: {e}", p.display()))?.to_rgba8();
    let size = [img.width(), img.height()];
    Ok((img.into_raw(), size))
}

fn save(r: &mut Renderer, scene: &Scene, path: &Path) -> Result<(), String> {
    // OSU_RS_GPU_REPORT: keep timing on so each picture reports the pass times of a frame a moment earlier
    // (consecutive pictures differ, so blur transitions are timed too).
    let report = std::env::var_os("OSU_RS_GPU_REPORT").is_some();
    if report {
        r.set_gpu_timing(true);
    }
    let stats = r.render(scene).map_err(|e| e.to_string())?;
    if report {
        crate::say!("{}", crate::diag::gpu_report_line(&stats, r.size()));
        if let Some(d) = stats.gpu_time {
            crate::say!(
                "gpu-pass: total {:.3} ms; {}",
                d.as_secs_f64() * 1e3,
                osu_render::PassKind::NAMES.iter().zip(&stats.gpu_pass_ns).filter(|(_, ns)| **ns > 0).map(|(n, ns)| format!("{n} {:.3} ms", *ns as f64 / 1e6)).collect::<Vec<_>>().join(", ")
            );
        }
    }
    let img = r.read_pixels().map_err(|e| e.to_string())?;
    img.save(path).map_err(|e| format!("cannot save {}: {e}", path.display()))
}

/// The frame times to run for the pictures at `times`: every 4 ms step before a picture, then the picture's own time.
fn steps_to(from: f64, t: f64) -> impl Iterator<Item = f64> {
    let first = (from / STEP_MS).ceil() * STEP_MS;
    std::iter::successors(Some(first), |at| Some(at + STEP_MS)).take_while(move |&at| at < t - 1e-6).chain([t])
}

pub fn run(args: &Args, screen: &str) -> Result<(), String> {
    let (w, h) = args.size;
    let osu = args.osu.as_ref().ok_or("--screen needs --osu <map>")?;
    let assets = crate::skin::asset_dir().ok_or("lazer's screens need the folder .assets/lazer (or OSU_RS_ASSETS)")?;
    let work: PathBuf = std::env::temp_dir().join(format!("osu-rs-screens-{}", std::process::id()));
    std::fs::create_dir_all(&work).map_err(|e| e.to_string())?;
    let result = draw(args, screen, osu, &assets, &work, (w, h));
    let _ = std::fs::remove_dir_all(&work);
    result
}

fn draw(args: &Args, screen: &str, osu: &Path, assets: &Path, work: &Path, (w, h): (u32, u32)) -> Result<(), String> {
    let mut host = pollster::block_on(Renderer::new_offscreen(w, h, RenderConfig { background: crate::app::BLACK, ..Default::default() })).map_err(|e| e.to_string())?;
    // one renderer in this process, as in the window: the registry's pixel copies go once uploaded (what the game holds)
    osu_render::release_ui_pixels_after_upload(true);
    crate::say!("adapter: {}", host.adapter_name());
    // OSU_RS_GPU_REPORT also wants the fill numbers (the gpu_report_line prints them).
    if std::env::var_os("OSU_RS_GPU_REPORT").is_some() {
        host.set_fill_stats(true);
    }
    let size = [w as f32, h as f32];
    osu_lazer::rng::reseed(osu_lazer::rng::ORACLE_SEED);
    let lib = one_map_library(osu, work)?;
    let (set, diff) = lib.difficulty(DifficultyRef { set: SetId(0), index: 0 }).ok_or("missing fixture map")?;
    // the song select holds the pictures behind every screen (as in the window), the default one here
    let mut sel = LazerSelect::new(Arc::clone(&lib), lazer_select::read_fonts(assets)?, assets.to_path_buf(), size);
    let (px, psize) = default_picture(assets)?;
    sel.set_default_picture(&mut host, &px, psize);
    sel.set_manual_clock(0.0);
    let mut times = args.fixture_times.clone();
    times.sort_by(f64::total_cmp);
    let dir = args.png_dir.as_ref().ok_or("--screen needs --png-dir")?;
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let mut scene = Scene::new();
    let walk_step = std::cell::Cell::new(0usize);
    let path_of = |t: f64| dir.join(if walk_step.get() == 0 { format!("frame_{:08.0}.png", t.max(0.0)) } else { format!("walk{}_frame_{:08.0}.png", walk_step.get(), t.max(0.0)) });

    // `walk`: the screens a player passes through, drawn one after the other by the one renderer (what a window does)
    let screens: &[&str] = if screen == "walk" { &["main-menu", "song-select", "player-loader", "results", "song-select"] } else { std::slice::from_ref(&screen) };
    for (step, &screen) in screens.iter().enumerate() {
    if screens.len() > 1 {
        walk_step.set(step + 1);
    }
    let mut last = 0.0;
    match screen {
        "main-menu" => {
            let mut menu = LazerMenu::new(lazer_select::read_fonts(assets)?, assets, size);
            menu.skip_intro();
            // lazer: UiTreeCommand.cs binds the imported map before SongTicker loads.
            menu.set_song(&set.title, &set.artist);
            // the oracle's `BackgroundScreenDefault.currentDisplay` (its picture is menu-background-7)
            sel.set_menu_display(6);
            sel.menu_bg.set_first_load_async(false);
            let src = BeatSource::default();
            menu.set_manual_clock(0.0);
            menu.frame(&src);
            for &t in &times {
                for at in steps_to(last, t) {
                    menu.set_manual_clock(at);
                    sel.set_manual_clock(at);
                    menu.frame(&src);
                    // lazer: BackgroundScreenDefault.Next queues the first picture. Decode synchronously
                    // after the delay so the captured frame doesn't depend on the worker's wall time.
                    if at > NEXT_DELAY_MS {
                        sel.pump_menu_picture(&mut host);
                    }
                }
                last = t;
                scene.clear();
                sel.draw_menu_picture(&mut scene, w as f32, h as f32, menu.background_level());
                menu.draw(&mut scene);
                // the local profile page over the menu (a picture of it for the review of the page; the toolbar's own clock is the wall clock)
                if std::env::var_os("OSU_RS_PROFILE_PAGE").is_some() {
                    crate::lazer_profile::demo_page(&mut scene, (w, h), &mut |s| {
                        let _ = host.render(s);
                    });
                }
                save(&mut host, &scene, &path_of(t))?;
                crate::say!("{}: t={t:.0} ms", path_of(t).display());
            }
        }
        "song-select" | "mod-select" => {
            // lazer: the selected beatmap is the imported one (`select` is not used: it would ask the library for a picture)
            sel.host.screen.model.set_current_beatmap(Some((0, 0)));
            sel.host.screen.set_global_beatmap(&mut sel.host.tree, Some((0, 0)));
            // the selection's numbers are parsed on a worker now: wait for them, so the captured
            // frames do not depend on the worker's wall time (as the menu picture does below)
            sel.wait_for_selection(std::time::Duration::from_secs(30));
            // the window's background rater gives an imported map its star rating; here it is waited for (the oracle's map has lazer's)
            {
                let worker = osu_library::StarWorker::start(&lib, work);
                let began = std::time::Instant::now();
                while !worker.is_finished() && began.elapsed().as_secs() < 30 {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                sel.apply_stars(&worker.drain());
            }
            if args.scores > 0 {
                let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64);
                let take = (args.scores as usize).min(ORACLE_SCORES.len());
                let rows: Vec<osu_menu::ScoreRow> = ORACLE_SCORES[..take]
                    .iter()
                    .map(|&(name, rank, score, combo, accuracy, mods, _, age)| osu_menu::ScoreRow { rank: rank.into(), name: name.into(), score, combo, accuracy, mods: mods.into(), date_ms: now_ms - age as i64 })
                    .collect();
                let misses: Vec<u32> = ORACLE_SCORES[..take].iter().map(|s| s.6).collect();
                let md5 = diff.md5.as_ref().ok_or("missing MD5 for imported score fixture")?;
                sel.set_scores(Some(md5.to_string().into()), &rows, &misses, &[]);
            }
            sel.frame(None, &mut host);
            if screen == "mod-select" {
                sel.open_mods(&osu_menu::PlayOptions { speed: 1.25, hidden: true, ..Default::default() });
            }
            for &t in &times {
                for at in steps_to(last, t) {
                    sel.set_manual_clock(at);
                    sel.frame(None, &mut host);
                }
                last = t;
                scene.clear();
                sel.draw(&mut scene, w as f32, h as f32);
                save(&mut host, &scene, &path_of(t))?;
                crate::say!("{}: t={t:.0} ms", path_of(t).display());
            }
        }
        "player-loader" => {
            let mut flow = Flow::new(Some(assets.to_path_buf()));
            let beatmap = osu_lazer::player_loader::slice::read_beatmap(osu);
            let settings = crate::settings::current();
            // lazer's defaults (OsuConfigManager: DimLevel 0.7, HitsoundVolume 0.6), as the oracle's fresh realm has them; the player's own settings are not read
            let values = osu_lazer::player_loader::LoaderSettings { dim: 0.7, hitsound_volume: 0.6, disable_clicks: settings.disable_mouse_buttons, ..Default::default() };
            // lazer: the oracle has no difficulty calculation, its star chip shows the default rating 0.00 (the real game sends the computed one)
            flow.begin_loader(size, &beatmap, &values, osu_lazer::player_loader::LoaderConfig::default(), None, 0.7)?;
            let run = flow.loader.as_mut().ok_or("no loader")?;
            run.set_stars(0.0);
            // `--window-inactive --freeze-player-load` of the oracle (the video clips' setup, `player_loader_inactive_pixels.rs`): its hidden window
            // is not active, so once the player is loaded the loader shows "Loading paused..."; the load itself takes no screen time
            let inactive = args.window_inactive;
            run.set_window_active(!inactive);
            if inactive {
                run.set_stars_arrive_ms(osu_lazer::player_loader::slice::STARS_ARRIVE_MS);
            }
            run.set_manual_clock(0.0);
            // the oracle builds the screen while its clock is frozen: a few frames run before time 0
            for _ in 0..osu_lazer::player_loader::slice::PREROLL_FRAMES {
                run.frame();
            }
            for &t in &times {
                for at in steps_to(last, t) {
                    run.set_manual_clock(at);
                    sel.set_manual_clock(at);
                    // without `--window-inactive` the oracle's player is never ready (its load does not end), so `Prepare` is left unanswered;
                    // with it the load ends at once and the loader waits for the window
                    let actions = run.frame();
                    if inactive && actions.iter().any(|a| matches!(a, crate::lazer_flow::LoaderAction::Prepare)) {
                        run.player_loaded();
                    }
                    sel.set_flow_blur(run.blur());
                    sel.pump_picture(&mut host);
                }
                last = t;
                scene.clear();
                sel.draw_picture(&mut scene, w as f32, h as f32, run.level());
                run.draw(&mut scene);
                save(&mut host, &scene, &path_of(t))?;
                crate::say!("{}: t={t:.0} ms", path_of(t).display());
            }
        }
        "results" => {
            let mut flow = Flow::new(Some(assets.to_path_buf()));
            // the oracle shows a bare `SoloResultsScreen(info)`: no Player before it, so no retry button and no flairs
            flow.begin_results_with(size, osu_lazer::results::slice::oracle_score(), Vec::new(), Default::default(), osu_lazer::results::screen::ScreenConfig::default())?;
            let run = flow.results.as_mut().ok_or("no results screen")?;
            run.set_manual_clock(0.0);
            for &t in &times {
                for at in steps_to(last, t) {
                    run.set_manual_clock(at);
                    sel.set_manual_clock(at);
                    run.frame();
                    sel.set_flow_blur(run.blur());
                    sel.pump_picture(&mut host);
                }
                last = t;
                scene.clear();
                sel.draw_picture(&mut scene, w as f32, h as f32, run.level());
                run.draw(&mut scene);
                save(&mut host, &scene, &path_of(t))?;
                crate::say!("{}: t={t:.0} ms", path_of(t).display());
            }
        }
        other => return Err(format!("--screen {other:?}")),
    }
    if std::env::var_os("OSU_RS_GPU_REPORT").is_some() {
        let g = osu_render::gpu_memory();
        let mb = |b: u64| b as f64 / 1048576.0;
        crate::say!("after {screen}: ui pages {:.1} MB, image pages {:.1} MB, pictures {:.1} MB, glyphs {:.1} MB, total {:.1} MB", mb(g.ui_pages), mb(g.image_pages), mb(g.pictures), mb(g.glyph_atlas), mb(g.total()));
    }
    }
    Ok(())
}
