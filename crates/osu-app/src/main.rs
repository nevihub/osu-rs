// A GUI exe: a double-click opens no console window. `console::init` brings terminal output back.
#![windows_subsystem = "windows"]

use osu_app::{app, args, console, loader, offscreen, shell, sounds};
use std::process::ExitCode;

fn main() -> ExitCode {
    console::init();
    osu_app::hub::mark_start();
    osu_app::qos::init_process();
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

fn run(args: args::Args) -> Result<(), String> {
    if args.words.is_empty() && args.osz.is_none() && args.osu.is_none() {
        // The song menu will open a window: start the GPU, the fonts and the skin pictures now, beside the library open.
        osu_app::ui_assets::warm_up();
        return shell::run(args);
    }
    let offscreen_run = args.offscreen() || args.sound_report;
    let Some(loaded) = loader::load(&args, !offscreen_run)? else { return Ok(()) };
    if args.sound_report {
        sounds::report::run(&args, loaded)
    } else if offscreen_run { offscreen::run(&args, loaded) } else { app::run(args, loaded) }
}
