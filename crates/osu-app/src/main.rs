use osu_app::{app, args, loader, offscreen, shell, sounds};
use std::process::ExitCode;

fn main() -> ExitCode {
    osu_app::hub::mark_start();
    osu_app::qos::init_process();
    let args = match args::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(msg) => {
            if !msg.is_empty() {
                eprintln!("osu-app: {msg}");
            }
            eprintln!("{}", args::USAGE);
            return ExitCode::from(2);
        }
    };
    match run(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("osu-app: {msg}");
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
