use osu_app::{app, args, console, game, loader, offscreen};
use std::process::ExitCode;

#[cfg(feature = "memprof")]
#[global_allocator]
static ALLOC: osu_app::memprof::Prof = osu_app::memprof::Prof;

pub fn start() -> ExitCode {
    #[cfg(feature = "memprof")]
    osu_app::memprof::start();
    console::init();
    console::install_panic_box();
    osu_app::hub::mark_start();
    osu_app::diag::init();
    osu_app::qos::init_process();
    let args = match args::parse_os(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(msg) => {
            let mut text = String::new();
            if !msg.is_empty() {
                text = format!("osu-app: {msg}\n");
            }
            text.push_str(if osu_app::edition::pure() {
                "usage: osu-pure [import files or search words] [--osz FILE] [--replay FILE] [--mods MODS] [--auto] [--benchmark-uncapped] [--lazer-input-timing] [--mute]"
            } else {
                args::USAGE
            });
            osu_app::errsay!("{text}");
            console::report_failure(&text);
            return ExitCode::from(2);
        }
    };
    let result = run(args);
    osu_app::replays::flush_saves();
    // No path out of `run` may leave the GPU prewarm thread inside driver initialisation while the
    // process exits: its native destructors then race that thread and crash intermittently.
    osu_render::Renderer::prewarm_wait();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            osu_app::errsay!("osu-app: {msg}");
            console::report_failure(&format!("osu-app: {msg}"));
            ExitCode::FAILURE
        }
    }
}

fn run(mut args: args::Args) -> Result<(), String> {
    if let (Some(map), Some(replay)) = (&args.osu, &args.practice_report) {
        let report = osu_app::practice_report::report_with_hit_animations(
            map, replay, args.compare.as_deref(), osu_app::settings::saved_hit_animations(),
        )?;
        osu_app::say!("{report}");
        return Ok(());
    }
    // One windowed game per data folder (lazer: `Program.Main`'s `IsPrimaryInstance` check): this launch
    // takes the instance name, or — when another copy already holds it — hands its importable files
    // (`.osz` / `.olz` / `.osk` / `.osr` words, `--osz`, `--replay`) to that copy and ends; a bare second launch
    // ends with nothing handed over. Modes that open no window, time-boxed bench/test runs (`--exit-after`,
    // `--menu-script`) and the offscreen picture never take part: they run beside a game as they always
    // have. `--mute` only silences the sound, so a muted windowed launch still takes part.
    let _single_instance = if args.list_only || args.offscreen() || args.exit_after.is_some() || args.menu_script.is_some() {
        None
    } else {
        let importable = |p: &std::path::Path| osu_app::dropped::kind_of(p) != osu_app::dropped::Kind::Other && p.is_file();
        let mut files: Vec<std::path::PathBuf> = args.words.iter().map(std::path::PathBuf::from).chain(args.file_words.iter().cloned()).filter(|p| importable(p)).collect();
        if let Some(osz) = &args.osz && importable(osz) {
            files.push(osz.clone());
        }
        if let Some(replay) = &args.replay && importable(replay) {
            files.push(replay.clone());
        }
        let cb_args = args.clone();
        match osu_app::handoff::claim_or_handover(&files, move |fs| {
            fs.into_iter().for_each(|f| osu_app::dropped::drop_file(f, &cb_args));
        }) {
            osu_app::handoff::Claim::Primary(listener) => {
                osu_app::errsay!("single instance: this copy is the running game");
                Some(listener)
            }
            osu_app::handoff::Claim::HandedOver => {
                if files.is_empty() {
                    osu_app::errsay!("single instance: another copy is already running");
                } else {
                    osu_app::errsay!("import: handed to the running game");
                }
                return Ok(());
            }
            osu_app::handoff::Claim::Unavailable => {
                osu_app::diag_warn!("single instance: no lock could be taken; this copy runs without hand-over");
                None
            }
        }
    };
    #[cfg(windows)]
    osu_library::clean_abandoned_realm_copies();
    // A start that opens a window proves the event loop can be made before any background work starts
    // (first-launch download, GPU prewarm, library threads): a missing window library then fails here,
    // with nothing running yet, instead of leaving those threads to be abandoned at process exit.
    if !(args.list_only || args.offscreen()) {
        osu_app::event_loop::give_back(osu_app::event_loop::take()?);
    }
    // A start that opens a window arms the crash guard before the GPU is touched: a marker from a start that never
    // reached its first frame makes Auto use DX12.
    // Every clean way out of this start below (a loader error for bad search words, a cancelled
    // first-launch download, a failure shown to the player) clears the crash marker when the guard drops
    // at the end of `run`; only a native crash leaves it for the next start to read. A pure argument
    // error never gets here: `args::parse` runs before `arm`, in `main`.
    let _gpu_exit = if !(args.list_only || args.offscreen()) {
        args.backend = osu_app::gpu_guard::arm(args.backend);
        Some(osu_app::gpu_guard::exit_guard())
    } else {
        None
    };
    // lazer's fonts, pictures, sounds and shaders come from the player's own lazer install (nothing of ppy's is
    // bundled): copied to a cache folder on the first launch and after a lazer update. A run that opens no window
    // goes on without them (its screens say what is missing); a window needs them.
    match osu_app::skin::prepare_assets() {
        Ok(src) => osu_app::errsay!("lazer resources: {src:?}"),
        Err(msg) if args.list_only || args.offscreen() => osu_app::diag_warn!("{}", osu_app::firstrun::describe_missing(&msg)),
        // No lazer and no earlier download: a first-launch screen downloads ppy's public resources package (once).
        Err(msg) => {
            if !osu_app::firstrun::run(&msg, &args)? {
                // A cancelled first launch is exactly when the run file matters (which backend and driver
                // were tried); the game loop's own exits flush it, this early return must too.
                osu_app::diag::flush();
                return Ok(());
            }
            osu_app::gpu_guard::rearm();
            let src = osu_app::skin::prepare_assets().map_err(|e| format!("the download finished but the resources are not usable: {e}"))?;
            osu_app::errsay!("lazer resources: {src:?}");
        }
    }
    // `.osz`, `.osk` and `.osr` files dropped on the exe (or named alone): import them (sets into the songs folder,
    // skins into the skins folder, replays into the replays folder), then open the song menu.
    let dropped = !(args.words.is_empty() && args.file_words.is_empty())
        && args.words.iter().map(std::path::Path::new).chain(args.file_words.iter().map(|p| p.as_path())).all(|p| {
            osu_app::dropped::kind_of(p) != osu_app::dropped::Kind::Other && p.is_file()
        });
    if dropped && args.osz.is_none() && args.osu.is_none() {
        let words = std::mem::take(&mut args.words);
        let files: Vec<std::path::PathBuf> = words.iter().map(std::path::PathBuf::from).chain(std::mem::take(&mut args.file_words)).collect();
        let out = osu_app::dropped::import_all(&files, || loader::open_library(&args), osu_app::own_skins::dir().as_deref());
        osu_app::errsay!("import: {}", out.message);
    }
    let opening_menu = args.words.is_empty() && args.file_words.is_empty() && args.osz.is_none() && args.osu.is_none();
    if !(args.list_only || args.offscreen())
        && osu_app::settings::presentation() == osu_app::settings::Presentation::Lazer
    {
        osu_app::mod_presets::warm_up();
        osu_app::lazer_settings::warm_up();
        if opening_menu
            && let Some(dir) = osu_app::skin::asset_dir()
        {
            osu_lazer::main_menu::events::Assets::warm_intro_logos(&dir);
        }
    }
    if opening_menu {
        // The song menu will open a window: start the GPU, the fonts and the skin pictures now, beside the library open.
        osu_app::ui_assets::warm_up_menu(args.backend);
        osu_app::startup_tips::start();
        return game::run(args);
    }
    let offscreen_run = args.offscreen();
    let Some(loaded) = loader::load(&args, !offscreen_run)? else { return Ok(()) };
    if args.audio_wav.is_some() {
        osu_app::audio_render::run(&args, loaded)
    } else if args.fixture.is_some() {
        osu_app::fixture::run(&args, loaded)
    } else if offscreen_run { offscreen::run(&args, loaded) } else { app::run(args, loaded) }
}
