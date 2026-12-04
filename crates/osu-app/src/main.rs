use osu_app::{app, args, loader, offscreen};
use std::process::ExitCode;

fn main() -> ExitCode {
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
    let offscreen_run = args.offscreen();
    let Some(loaded) = loader::load(&args, !offscreen_run)? else { return Ok(()) };
    if offscreen_run { offscreen::run(&args, loaded) } else { app::run(args, loaded) }
}
