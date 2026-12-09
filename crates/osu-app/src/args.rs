//! Command line.

use osu_core::Mods;
use std::path::PathBuf;

pub const USAGE: &str = "usage: osu-app <search words...> [--pick N] [--mods HR+DT] [--rate 0.75] [--index <path>] [--osz <file>] [--osu <file>]
               [--list] [--fps-cap N] [--exit-after SECONDS] [--size WxH]
               [--auto] [--offset MS] [--start-at MS] [--mute] [--no-hitsounds]
               [--volume 0..1] [--music-volume 0..1] [--effects-volume 0..1] [--exclusive]
               [--skin <name words|argon>]
               [--ar N] [--cs N] [--od N] [--hp N] [--loop <a_ms>,<b_ms>] [--no-fail-practice] [--no-mouse-buttons] [--no-raw-input] [--blocking-pace] [--preview-delay MS]
               [--png <file> --at <ms> [--settle <ms>]] [--png-dir <dir> (--from <ms> --to <ms> --step <ms> | --times <ms,ms,...>)] [--replay <frames.json>] [--loop-cycles N]
               [--screen main-menu|song-select|mod-select|player-loader|results --osu <map> --png-dir <dir> --times <ms,...> [--scores N]]
               [--windowed] [--display windowed|borderless|fullscreen] [--stats] [--render-thread] [--backend auto|dx12|vulkan] [--frame-latency 1..3] [--sound-report --replay <frames.json>] [--menu-script a,b,c]
               [--fixture <folder> --times 5644,6044 [--fixture-name N]]
without search words the song menu opens
play mode is the default (mouse + Z/X or mouse buttons); --auto watches the game play itself";

#[derive(Debug, Clone)]
pub struct Args {
    pub words: Vec<String>,
    /// 1-based number of the match to play.
    pub pick: usize,
    pub mods: Mods,
    /// The mods osu-core's `Mods` does not hold (Traceable, Flashlight, No Fail, Sudden Death, Perfect).
    pub extras: crate::mod_extras::ModExtras,
    pub rate: Option<f64>,
    pub index: Option<PathBuf>,
    pub osz: Option<PathBuf>,
    /// Load this .osu file directly (pictures only; no audio).
    pub osu: Option<PathBuf>,
    pub list_only: bool,
    pub fps_cap: Option<f64>,
    /// `--fps-cap` was given on the command line (an options change must not replace it).
    pub fps_cap_cli: bool,
    pub exit_after: Option<f64>,
    pub size: (u32, u32),
    pub png: Option<PathBuf>,
    pub at: f64,
    /// `--settle MS`: before a picture, the overlays that run on the window's clock (the stats overlay) run this many real ms.
    pub settle: f64,
    pub png_dir: Option<PathBuf>,
    /// `--audio-wav <file>`: no window, no device: the play's mixed sound written as a WAV (see `audio_render.rs`); `--to` ends it.
    pub audio_wav: Option<PathBuf>,
    /// `--audio-music <file>`: with `--audio-wav`, the music (an mp3 or ogg); without it only the hit sounds sound.
    pub audio_music: Option<PathBuf>,
    /// `--audio-step <ms>`: with `--audio-wav`, the virtual time between two updates of the play (the oracle's `--step-ms`); default 1.
    pub audio_step: f64,
    pub from: f64,
    pub to: f64,
    pub step: f64,
    /// Watch mode: the game plays itself.
    pub auto: bool,
    /// Notes later than the music by this many ms (negative: earlier).
    pub offset: f64,
    /// The global offset from our settings (lazer's sign, multiplied by the rate); `None`: lazer's own global offset.
    pub global_offset: Option<f64>,
    /// Begin at this map time.
    pub start_at: Option<f64>,
    /// Music and hit sounds at volume 0.
    pub mute: bool,
    pub no_hitsounds: bool,
    /// `--volume`: replaces lazer's master volume (`VolumeUniversal`).
    pub volume: Option<f32>,
    /// `--music-volume`: replaces lazer's music volume.
    pub music_volume: Option<f32>,
    /// `--effects-volume`: replaces lazer's hit sound and effect volumes.
    pub effects_volume: Option<f32>,
    /// lazer: `HitsoundVolume`, the gameplay mixer; unset, `--effects-volume` stands for it too.
    pub hitsound_volume: Option<f32>,
    /// Open the sound device in WASAPI exclusive mode (for the whole run).
    pub exclusive: bool,
    /// Switch the sound device to exclusive mode only while a map plays (the "Exclusive audio output" setting); the
    /// menus stay in shared mode, so other programs keep their sound there.
    pub exclusive_in_play: bool,
    /// Play the `--replay` through the judge and the sound director with no window and no device, then print what
    /// sounded.
    pub sound_report: bool,
    /// Pictures: drive the judge with the frames of this replay file (`reference/golden/*.frames.json`).
    pub replay: Option<PathBuf>,
    /// `--skin`: the words of a skin name from the index, or `argon`. `None`: the skin lazer has selected.
    pub skin: Option<String>,
    /// `--loop a,b`: the practice section from map ms `a` to `b`.
    pub loop_points: Option<(f64, f64)>,
    /// The play really stops when lazer's health runs out, as in lazer (the No Fail mod turns it off). On by default;
    /// `--no-fail-practice` turns it off for a run (it then only notes when it would have); `--fail` is kept and does nothing new.
    pub fail: bool,
    /// `--no-mouse-buttons`: only Z and X hit.
    pub no_mouse_buttons: bool,
    /// `--no-raw-input`: stamp Z, X, mouse buttons and the cursor when the window handles them (winit), not when
    /// Windows reports them (the raw input thread). For comparing the two.
    pub no_raw_input: bool,
    /// `--blocking-pace`: test-only. The frame-rate cap sleeps and spins inside the redraw handler, as the app did
    /// before; for measuring what the event loop wait gained.
    pub blocking_pace: bool,
    /// `--preview-delay MS`: how long the menu's selection rests before the music preview starts.
    pub preview_delay: Option<std::time::Duration>,
    /// Pictures: play the section loop through this many attempts before the picture (needs `--loop` and `--replay`).
    pub loop_cycles: u32,
    /// `--menu-script a,b,c`: test-only. Steps the menu takes by itself, one every 0.4 s: key names (`enter`, `esc`,
    /// `up`, `down`, `left`, `right`, `pgup`, `pgdn`, `home`, `end`, `tab`, `backspace`, `f1` to `f10`) or text to type.
    pub menu_script: Option<Vec<String>>,
    /// `--play-keys 5:esc,6:down,6.5:enter`: test-only. Keys pressed by themselves during a play: seconds since the
    /// play window opened, then a key name (`esc`, `enter`, `up`, `down`, `r`).
    pub play_keys: Vec<(f64, String)>,
    /// `--fixture <folder>`: the gameplay fixture run (see `fixture.rs`): pictures and a record of what was drawn and
    /// which samples sounded, at `--times`, for the comparison with lazer's `ui-tree player` oracle target.
    pub fixture: Option<PathBuf>,
    pub fixture_name: Option<String>,
    /// `--osu-set-dir DIR`: with `--osu`, the folder is the map's set: its files are the map's own pictures and sounds (the oracle's `--set-folder`).
    pub osu_set_dir: Option<PathBuf>,
    /// `--times a,b,c`: the fixture's capture times, gameplay time in ms.
    pub fixture_times: Vec<f64>,
    /// `--screen main-menu|song-select|player-loader|results` with `--png-dir` and `--times`: pictures of lazer's screen at those
    /// screen times (ms of the oracle's 4 ms clock), see `offscreen_screens.rs`.
    pub screen: Option<String>,
    /// `--scores N`: with `--screen song-select`, the oracle's first N made-up local scores in the ranking list (0 to 3).
    pub scores: u32,
    /// `--window-inactive`: with `--screen player-loader`, the oracle's `--window-inactive --freeze-player-load` setup (the player loads at once, the window is not active).
    pub window_inactive: bool,
    /// `--hud-warmup <ms>`: how long before the first picture the offscreen play's HUD starts running (default 600; lazer's HUD runs from the lead-in, so its health bar's fill-up is over).
    pub hud_warmup: f64,
    /// `--windowed`: open in a window whatever the display mode setting says (the test flags imply it).
    pub windowed: bool,
    /// `--display windowed|borderless|fullscreen`: this display mode for the run, also with the test flags (a
    /// benchmark in fullscreen with `--exit-after`).
    pub display: Option<crate::settings::DisplayMode>,
    /// `--stats`: the stats overlay (Ctrl+F11) shows from the first frame, so test and benchmark runs show their numbers.
    pub stats: bool,
    /// `--render-thread`: run GPU submit and present on a second thread (restart-level choice; adds ~1 frame of visual latency).
    pub render_thread: bool,
    /// `--backend <auto|dx12|vulkan>`: graphics backend preference (overridden by `WGPU_BACKEND`).
    pub backend: osu_render::BackendPreference,
    /// `--frame-latency <1..3>`: frames the swap chain may queue (test runs; the default of 1 is lowest latency).
    pub frame_latency: Option<u32>,
}

impl Args {
    /// The frame cap after the options changed: a command-line cap stays, otherwise the settings' one.
    pub fn cap_after_settings(&self, from_settings: Option<f64>) -> Option<f64> {
        if self.fps_cap_cli { self.fps_cap } else { from_settings }
    }

    /// Whether the play really ends when it fails (`--fail`, Sudden Death, Perfect, Accuracy Challenge; never with No Fail).
    pub fn enforce_fail(&self) -> bool {
        // lazer: Accuracy Challenge is a fail condition too (`ModFailCondition`)
        self.extras.enforce_fail(self.fail) || (self.mods.assist.accuracy_challenge.is_some() && !self.extras.no_fail)
    }

    pub fn offscreen(&self) -> bool {
        self.png.is_some() || self.png_dir.is_some() || self.fixture.is_some() || self.audio_wav.is_some()
    }
}

fn value<I: Iterator<Item = String>>(it: &mut I, flag: &str) -> Result<String, String> {
    it.next().ok_or_else(|| format!("{flag} needs a value"))
}

/// The slowest and fastest play speed (the menu's speed, `--rate`, DT and HT all stay inside).
pub const MIN_RATE: f64 = 0.25;
pub const MAX_RATE: f64 = 3.0;

fn number<I: Iterator<Item = String>>(it: &mut I, flag: &str) -> Result<f64, String> {
    let v = value(it, flag)?;
    match v.parse::<f64>() {
        Ok(n) if n.is_finite() => Ok(n),
        _ => Err(format!("{flag}: {v:?} is not a number")),
    }
}

/// A volume: 0 to 1.
fn fraction<I: Iterator<Item = String>>(it: &mut I, flag: &str) -> Result<f32, String> {
    let v = number(it, flag)?;
    if !(0.0..=1.0).contains(&v) {
        return Err(format!("{flag} takes a number from 0 to 1"));
    }
    Ok(v as f32)
}

pub fn parse<I: Iterator<Item = String>>(it: I) -> Result<Args, String> {
    let mut it = it.peekable();
    let mut a = Args {
        words: Vec::new(),
        pick: 1,
        mods: Mods::none(),
        extras: crate::mod_extras::ModExtras::default(),
        rate: None,
        index: None,
        osz: None,
        osu: None,
        list_only: false,
        fps_cap: None,
        fps_cap_cli: false,
        exit_after: None,
        size: (1280, 720),
        png: None,
        at: 0.0,
        settle: 0.0,
        png_dir: None,
        audio_wav: None,
        audio_music: None,
        audio_step: 1.0,
        from: 0.0,
        to: 0.0,
        step: 100.0,
        auto: false,
        offset: 0.0,
        global_offset: None,
        start_at: None,
        mute: false,
        no_hitsounds: false,
        volume: None,
        music_volume: None,
        effects_volume: None,
        hitsound_volume: None,
        exclusive: false,
        exclusive_in_play: false,
        sound_report: false,
        replay: None,
        skin: None,
        loop_points: None,
        fail: true,
        no_mouse_buttons: false,
        no_raw_input: false,
        preview_delay: None,
        blocking_pace: false,
        loop_cycles: 0,
        menu_script: None,
        play_keys: Vec::new(),
        windowed: false,
        display: None,
        stats: false,
        render_thread: false,
        backend: osu_render::BackendPreference::Auto,
        frame_latency: None,
        fixture: None,
        fixture_name: None,
        osu_set_dir: None,
        fixture_times: Vec::new(),
        screen: None,
        scores: 0,
        window_inactive: false,
        hud_warmup: 600.0,
    };
    let (mut ar, mut cs, mut od, mut hp) = (None, None, None, None);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--pick" => {
                let n = number(&mut it, "--pick")?;
                if n < 1.0 || n.fract() != 0.0 {
                    return Err("--pick counts from 1".into());
                }
                a.pick = n as usize;
            }
            "--mods" => {
                let (core, extras) = crate::mod_extras::ModExtras::split_codes(&value(&mut it, "--mods")?)?;
                a.mods = Mods::from_codes(&core).map_err(|e| e.to_string())?;
                a.extras = extras;
                a.extras.apply_score_flags(&mut a.mods);
            }
            "--rate" => a.rate = Some(number(&mut it, "--rate")?),
            "--index" => a.index = Some(value(&mut it, "--index")?.into()),
            "--osz" => a.osz = Some(value(&mut it, "--osz")?.into()),
            "--osu" => a.osu = Some(value(&mut it, "--osu")?.into()),
            "--list" => a.list_only = true,
            "--fps-cap" => {
                a.fps_cap = Some(number(&mut it, "--fps-cap")?);
                a.fps_cap_cli = true;
            }
            "--exit-after" => a.exit_after = Some(number(&mut it, "--exit-after")?),
            "--size" => {
                let v = value(&mut it, "--size")?;
                let (w, h) = v.split_once('x').ok_or("--size WxH")?;
                a.size = (w.parse().map_err(|_| "--size WxH")?, h.parse().map_err(|_| "--size WxH")?);
            }
            "--png" => a.png = Some(value(&mut it, "--png")?.into()),
            "--at" => a.at = number(&mut it, "--at")?,
            "--settle" => a.settle = number(&mut it, "--settle")?,
            "--png-dir" => a.png_dir = Some(value(&mut it, "--png-dir")?.into()),
            "--audio-wav" => a.audio_wav = Some(value(&mut it, "--audio-wav")?.into()),
            "--audio-step" => a.audio_step = number(&mut it, "--audio-step")?,
            "--audio-music" => a.audio_music = Some(value(&mut it, "--audio-music")?.into()),
            "--from" => a.from = number(&mut it, "--from")?,
            "--to" => a.to = number(&mut it, "--to")?,
            "--step" => a.step = number(&mut it, "--step")?,
            "--auto" => a.auto = true,
            "--offset" => a.offset = number(&mut it, "--offset")?,
            "--start-at" => a.start_at = Some(number(&mut it, "--start-at")?),
            "--mute" => a.mute = true,
            "--windowed" => a.windowed = true,
            "--stats" => a.stats = true,
            "--display" => {
                a.display = Some(match value(&mut it, "--display")?.as_str() {
                    "windowed" => crate::settings::DisplayMode::Windowed,
                    "borderless" => crate::settings::DisplayMode::Borderless,
                    "fullscreen" => crate::settings::DisplayMode::Fullscreen,
                    v => return Err(format!("--display takes windowed, borderless or fullscreen, not {v:?}")),
                })
            }
            "--render-thread" => a.render_thread = true,
            "--backend" => {
                let v = value(&mut it, "--backend")?;
                a.backend = match v.to_ascii_lowercase().as_str() {
                    "auto" => osu_render::BackendPreference::Auto,
                    "dx12" | "d3d12" => osu_render::BackendPreference::Dx12,
                    "vulkan" | "vk" => osu_render::BackendPreference::Vulkan,
                    "any" => osu_render::BackendPreference::Any,
                    _ => return Err(format!("--backend: expected auto, dx12, or vulkan, got {v:?}")),
                };
            }
            "--frame-latency" => {
                let v = value(&mut it, "--frame-latency")?;
                a.frame_latency = Some(match v.parse::<u32>() {
                    Ok(n @ 1..=3) => n,
                    _ => return Err(format!("--frame-latency takes 1, 2 or 3, not {v:?}")),
                });
            }
            "--no-hitsounds" => a.no_hitsounds = true,
            "--volume" => a.volume = Some(fraction(&mut it, "--volume")?),
            "--music-volume" => a.music_volume = Some(fraction(&mut it, "--music-volume")?),
            "--hitsound-volume" => a.hitsound_volume = Some(fraction(&mut it, "--hitsound-volume")?),
            "--effects-volume" => a.effects_volume = Some(fraction(&mut it, "--effects-volume")?),
            "--exclusive" => a.exclusive = true,
            "--sound-report" => a.sound_report = true,
            "--replay" => a.replay = Some(value(&mut it, "--replay")?.into()),
            "--skin" => {
                let mut words = Vec::new();
                while let Some(w) = it.next_if(|w| !w.starts_with("--")) {
                    words.push(w);
                }
                if words.is_empty() {
                    return Err("--skin needs a skin name or argon".into());
                }
                a.skin = Some(words.join(" "));
            }
            "--ar" => ar = Some(number(&mut it, "--ar")? as f32),
            "--cs" => cs = Some(number(&mut it, "--cs")? as f32),
            "--od" => od = Some(number(&mut it, "--od")? as f32),
            "--hp" => hp = Some(number(&mut it, "--hp")? as f32),
            "--loop" => {
                let v = value(&mut it, "--loop")?;
                let (x, y) = v.split_once(',').ok_or("--loop <a_ms>,<b_ms>")?;
                let (x, y): (f64, f64) = (x.trim().parse().map_err(|_| "--loop <a_ms>,<b_ms>")?, y.trim().parse().map_err(|_| "--loop <a_ms>,<b_ms>")?);
                if y <= x {
                    return Err("--loop: b must be later than a".into());
                }
                a.loop_points = Some((x, y));
            }
            "--fail" => a.fail = true,
            "--no-fail-practice" => a.fail = false,
            "--no-mouse-buttons" => a.no_mouse_buttons = true,
            "--no-raw-input" => a.no_raw_input = true,
            "--blocking-pace" => a.blocking_pace = true,
            "--preview-delay" => a.preview_delay = Some(std::time::Duration::from_secs_f64(number(&mut it, "--preview-delay")?.max(0.0) / 1000.0)),
            "--menu-script" => {
                let v = value(&mut it, "--menu-script")?;
                a.menu_script = Some(v.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect());
            }
            "--play-keys" => {
                let v = value(&mut it, "--play-keys")?;
                for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    let (t, k) = item.split_once(':').ok_or_else(|| format!("--play-keys: {item:?} is not seconds:key"))?;
                    let t: f64 = t.parse().map_err(|_| format!("--play-keys: bad time in {item:?}"))?;
                    a.play_keys.push((t, k.to_ascii_lowercase()));
                }
            }
            "--fixture" => a.fixture = Some(value(&mut it, "--fixture")?.into()),
            "--fixture-name" => a.fixture_name = Some(value(&mut it, "--fixture-name")?),
            "--osu-set-dir" => a.osu_set_dir = Some(PathBuf::from(value(&mut it, "--osu-set-dir")?)),
            "--times" => {
                let v = value(&mut it, "--times")?;
                for item in v.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                    a.fixture_times.push(item.parse::<f64>().ok().filter(|t| t.is_finite()).ok_or_else(|| format!("--times: {item:?} is not a number"))?);
                }
            }
            "--screen" => a.screen = Some(value(&mut it, "--screen")?),
            "--window-inactive" => a.window_inactive = true,
            "--hud-warmup" => a.hud_warmup = number(&mut it, "--hud-warmup")?,
            "--scores" => a.scores = number(&mut it, "--scores")? as u32,
            "--loop-cycles" => a.loop_cycles = number(&mut it, "--loop-cycles")? as u32,
            "-h" | "--help" => return Err(String::new()),
            s if s.starts_with("--") => return Err(format!("unknown option {s}")),
            _ => a.words.push(arg),
        }
    }
    for (flag, v, lo, hi) in [("--ar", ar, 0.0, 11.0), ("--cs", cs, 0.0, 10.0), ("--od", od, 0.0, 11.0), ("--hp", hp, 0.0, 10.0)] {
        if let Some(v) = v
            && !(lo..=hi).contains(&v)
        {
            return Err(format!("{flag} takes a number from {lo} to {hi}"));
        }
    }
    a.mods.overrides.ar = ar.or(a.mods.overrides.ar);
    a.mods.overrides.cs = cs.or(a.mods.overrides.cs);
    a.mods.overrides.od = od.or(a.mods.overrides.od);
    a.mods.overrides.hp = hp.or(a.mods.overrides.hp);
    // One source of truth for the speed: the mods' rate, so the rate played is the rate scored and shown.
    if let Some(r) = a.rate {
        if !(MIN_RATE..=MAX_RATE).contains(&r) {
            return Err(format!("--rate takes a number from {MIN_RATE} to {MAX_RATE}"));
        }
        if (a.mods.rate - 1.0).abs() > 1e-9 && (a.mods.rate - r).abs() > 1e-9 {
            return Err(format!("--rate {r} and the DT or HT of --mods ({}) differ; give one", a.mods.rate));
        }
        a.mods.rate = r;
    }
    a.rate = Some(a.mods.rate).filter(|r| (r - 1.0).abs() > 1e-9);
    // Cinema plays itself
    a.auto |= a.extras.cinema;
    // `--replay file.osr`: the file's own mods and speed play (lazer's replay player takes the score's mods), not the command line's
    if let Some(p) = a.replay.as_ref().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("osr"))) {
        let setup = crate::replays::setup_of(&crate::replays::read(p)?)?;
        a.mods = setup.mods;
        a.extras = setup.extras;
        a.extras.apply_score_flags(&mut a.mods);
        a.rate = Some(a.mods.rate).filter(|r| (r - 1.0).abs() > 1e-9);
    }
    a.mods.check().map_err(|e| e.to_string())?;
    if a.png_dir.is_some() && a.fixture_times.is_empty() && (a.step <= 0.0 || a.to < a.from) {
        return Err("--png-dir needs --from <= --to and --step > 0, or --times <ms,ms,...>".into());
    }
    if let Some(sc) = &a.screen {
        if !["main-menu", "song-select", "mod-select", "player-loader", "results", "walk"].contains(&sc.as_str()) {
            return Err(format!("--screen {sc:?}: expected main-menu, song-select, player-loader or results"));
        }
        if a.png_dir.is_none() || a.fixture_times.is_empty() || a.osu.is_none() {
            return Err("--screen needs --osu <map>, --png-dir <dir> and --times <ms,ms,...>".into());
        }
    }
    if a.fixture.is_some() && a.fixture_times.is_empty() {
        return Err("--fixture needs --times <ms,ms,...>".into());
    }
    if a.audio_wav.is_some() && (a.osu.is_none() || a.to <= 0.0 || a.audio_step <= 0.0) {
        return Err("--audio-wav needs --osu <map>, --to <gameplay ms> and an --audio-step above 0".into());
    }
    if a.sound_report && a.replay.is_none() {
        return Err("--sound-report needs --replay <frames.json>".into());
    }
    // No words and no file: the song menu opens (windowed play only).
    if a.words.is_empty() && a.osz.is_none() && a.osu.is_none() && (a.offscreen() || a.sound_report || a.list_only) {
        return Err("give search words or --osz".into());
    }
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_words(s: &str) -> Result<Args, String> {
        parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn screen_pictures_need_a_map_a_folder_and_times() {
        let a = parse_words("--screen results --osu m.osu --png-dir out --times 0,4").unwrap();
        assert_eq!(a.screen.as_deref(), Some("results"));
        assert!(a.offscreen() && a.fixture_times == [0.0, 4.0]);
        assert!(parse_words("--screen results --osu m.osu --png-dir out").is_err());
        assert!(parse_words("--screen toolbar --osu m.osu --png-dir out --times 0").is_err());
    }

    #[test]
    fn a_command_line_fps_cap_survives_an_options_change() {
        let cli = parse_words("song --fps-cap 144").unwrap();
        assert_eq!(cli.cap_after_settings(Some(60.0)), Some(144.0));
        let none = parse_words("song").unwrap();
        assert_eq!(none.cap_after_settings(Some(60.0)), Some(60.0));
        assert_eq!(none.cap_after_settings(None), None);
    }

    #[test]
    fn rate_is_the_mods_rate() {
        assert_eq!(parse_words("song --rate 0.75").unwrap().mods.rate, 0.75);
        assert_eq!(parse_words("song --mods DT").unwrap().mods.rate, 1.5);
        assert_eq!(parse_words("song --mods DT --rate 1.5").unwrap().mods.rate, 1.5);
        assert!(parse_words("song --mods DT --rate 1.2").is_err(), "two different speeds");
    }

    #[test]
    fn numbers_must_be_finite_and_the_rate_in_range() {
        for bad in ["NaN", "nan", "inf", "-inf", "0", "-1", "0.1", "9"] {
            assert!(parse_words(&format!("song --rate {bad}")).is_err(), "--rate {bad} is refused");
        }
        assert!(parse_words("song --offset NaN").is_err());
        assert!(parse_words("song --start-at inf").is_err());
    }

    #[test]
    fn frame_latency_flag_takes_one_to_three() {
        assert_eq!(parse_words("song").unwrap().frame_latency, None);
        assert_eq!(parse_words("song --frame-latency 2").unwrap().frame_latency, Some(2));
        assert!(parse_words("song --frame-latency 0").is_err());
        assert!(parse_words("song --frame-latency 4").is_err());
        assert!(parse_words("song --frame-latency x").is_err());
    }

    #[test]
    fn stats_and_display_flags() {
        assert!(!parse_words("song").unwrap().stats);
        assert!(parse_words("song --stats").unwrap().stats);
        assert_eq!(parse_words("song --display fullscreen").unwrap().display, Some(crate::settings::DisplayMode::Fullscreen));
        assert!(parse_words("song --display huge").is_err());
    }

    #[test]
    fn backend_flag_selects_preference() {
        assert_eq!(parse_words("song").unwrap().backend, osu_render::BackendPreference::Auto);
        assert_eq!(parse_words("song --backend dx12").unwrap().backend, osu_render::BackendPreference::Dx12);
        assert_eq!(parse_words("song --backend vulkan").unwrap().backend, osu_render::BackendPreference::Vulkan);
        assert_eq!(parse_words("song --backend auto").unwrap().backend, osu_render::BackendPreference::Auto);
        assert!(parse_words("song --backend metal").is_err());
    }

    #[test]
    fn audio_wav_needs_a_map_and_an_end() {
        let a = parse_words("--osu m.osu --audio-wav out.wav --audio-music m.mp3 --to 5000 --audio-step 2").unwrap();
        assert_eq!((a.audio_wav.as_deref(), a.audio_music.as_deref(), a.to, a.audio_step), (Some(std::path::Path::new("out.wav")), Some(std::path::Path::new("m.mp3")), 5000.0, 2.0));
        assert!(a.offscreen(), "no window opens");
        assert_eq!(parse_words("--osu m.osu --audio-wav out.wav --to 5000").unwrap().audio_step, 1.0);
        assert!(parse_words("--osu m.osu --audio-wav out.wav").is_err(), "no end");
        assert!(parse_words("--audio-wav out.wav --to 5000 song").is_err(), "no map file");
        assert!(parse_words("--osu m.osu --audio-wav out.wav --to 5000 --audio-step 0").is_err());
    }
}
