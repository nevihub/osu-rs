// A GUI exe: a double-click opens no console window. `console::init` brings terminal output back.
#![windows_subsystem = "windows"]

use osu_app::{app, args, console, loader, offscreen, shell, sounds};
use std::process::ExitCode;

#[cfg(feature = "memprof")]
#[global_allocator]
static ALLOC: osu_app::memprof::Prof = osu_app::memprof::Prof;

fn main() -> ExitCode {
    #[cfg(feature = "memprof")]
    osu_app::memprof::start();
    console::init();
    osu_app::hub::mark_start();
    osu_app::diag::init();
    osu_app::qos::init_process();
    #[cfg(all(feature = "sample", windows))]
    osu_app::sampler::start();
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(msg) => {
            let mut text = String::new();
            if !msg.is_empty() {
                text = format!("osu-app: {msg}\n");
            }
            text.push_str(args::USAGE);
            eprintln!("{text}");
            console::report_failure(&text);
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("osu-app: {msg}");
            console::report_failure(&format!("osu-app: {msg}"));
            ExitCode::FAILURE
        }
    }
}

fn run(mut args: args::Args) -> Result<(), String> {
    // lazer's fonts, pictures, sounds and shaders come from the player's own lazer install (nothing of ppy's is
    // bundled): copied to a cache folder on the first launch and after a lazer update. A run that opens no window
    // goes on without them (its screens say what is missing); a window needs them.
    match osu_app::skin::prepare_assets() {
        Ok(src) => eprintln!("lazer resources: {src:?}"),
        Err(msg) if args.list_only || args.offscreen() || args.sound_report => osu_app::diag_warn!("{msg}"),
        Err(msg) => return Err(msg),
    }
    // `.osz` files dropped on the exe (or named alone): import them into the songs folder, then open the song menu.
    let dropped = !args.words.is_empty()
        && args.words.iter().all(|w| {
            let p = std::path::Path::new(w);
            p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osz")) && p.is_file()
        });
    if dropped && args.osz.is_none() && args.osu.is_none() {
        let mut lib = loader::open_library(&args)?;
        for w in std::mem::take(&mut args.words) {
            lib.import_osz(std::path::Path::new(&w)).map_err(|e| format!("cannot import {w}: {e}"))?;
        }
    }
    if args.words.is_empty() && args.osz.is_none() && args.osu.is_none() {
        // The song menu will open a window: start the GPU, the fonts and the skin pictures now, beside the library open.
        osu_app::ui_assets::warm_up_menu(args.backend);
        return shell::run(args);
    }
    let offscreen_run = args.offscreen() || args.sound_report;
    let Some(loaded) = loader::load(&args, !offscreen_run)? else { return Ok(()) };
    if args.sound_report {
        sounds::report::run(&args, loaded)
    } else if args.fixture.is_some() {
        osu_app::fixture::run(&args, loaded)
    } else if offscreen_run { offscreen::run(&args, loaded) } else { app::run(args, loaded) }
}
