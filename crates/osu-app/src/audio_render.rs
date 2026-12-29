//! `--audio-wav <file>`: osu-rs's own mixed output of a play as a WAV, with no window and no sound device.
//!
//! The real engine ([`AudioEngine`]) runs on its device-free fake driver ([`osu_audio::FakeAudioDevice`]) on a virtual clock that
//! moves only when this module reads the mixer, so the same inputs give the same samples whatever the PC is doing. What drives it is
//! the game's own pieces: the auto player (or `--replay`) through the judge ([`PlayMode`]), the sound director and sound player
//! (`crate::sounds`), the music through the engine's clock, speed and pitch mode (`--mods DT`, `--rate`).
//!
//! It is the osu-rs side of `tools/audio-compare` (the lazer side is `lazer-oracle ui-tree player --audio-wav`, `UiAudioTap.cs`):
//! - Samples are 44.1 kHz stereo float, the rate lazer's own mixers run at. Mixer read `i` starts at frame `start_frame[i]` and hands the
//!   sounds the update at gameplay time `gameplay_ms[i]` started (a read is `--audio-step` ms of virtual time, like the oracle's host step); the
//!   sidecar `<file>.json` lists both for every read, and `rate`.
//! - The run starts at the lead-in start (the clock moves from there) and goes on until gameplay time `--to`.
//! - `--audio-music <file>` is the music (decoded whole before the clock starts); without it the play has hit sounds only.
//! - Hit sound volume and the other volumes are lazer's defaults (a fresh lazer storage, as the oracle runs on), not the user's; so is the platform
//!   offset (15 ms for Windows goldens, host default with `--audio-native-offset` for same-machine comparisons).
//!
//! Output: the WAV (32-bit float) and `<file>.json`.

use crate::args::Args;
use crate::input::{InputFrame, Judging};
use crate::loader::Loaded;
use crate::offsets::Offsets;
use crate::offscreen::{load_replay, Replay};
use crate::play::PlayMode;
use crate::playfield::Playfield;
use crate::sounds::{make_plan, AudioSettings, SoundPlayer, TimedSound};
use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
use serde_json::json;
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

/// lazer: `FramedBeatmapClock.WINDOWS_BASE_AUDIO_OFFSET`, the platform offset of a fresh lazer storage (no experimental WASAPI).
const LAZER_PLATFORM_OFFSET_MS: f64 = 15.0;
/// The rate lazer's own BASS mixers run at.
pub const SAMPLE_RATE: u32 = 44_100;
/// The frame where mixer read `step` starts: `round(step * step_ms * rate)`, so the reads never drift from the step grid.
fn frames_at(step: u64, step_ms: f64) -> u64 {
    (step as f64 * step_ms * f64::from(SAMPLE_RATE) / 1000.0).round() as u64
}

/// A 32-bit float stereo WAV.
fn write_wav(path: &std::path::Path, samples: &[f32]) -> Result<(), String> {
    let data = samples.len() * 4;
    let mut out = Vec::with_capacity(44 + data);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&3u16.to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
    out.extend_from_slice(&(SAMPLE_RATE * 8).to_le_bytes());
    out.extend_from_slice(&8u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data as u32).to_le_bytes());
    for s in samples {
        out.extend_from_slice(&s.to_le_bytes());
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    }
    std::fs::File::create(path).and_then(|mut f| f.write_all(&out)).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

pub fn run(args: &Args, loaded: Loaded) -> Result<(), String> {
    let path = args.audio_wav.as_ref().ok_or("--audio-wav needs a file")?;
    let map = Arc::new(loaded.map);
    // lazer's own defaults; `--music-volume 0` keeps the music playing (so the clock is the same) but silent: the hit sounds alone
    let mut settings = AudioSettings::default();
    if let Some(v) = args.music_volume {
        settings.music = v;
    }
    let reader = loaded.set_files.as_deref();
    let classic_fallback = reader.is_some_and(|read| crate::legacy::beatmap::for_play_all(args.skin.as_deref(), &loaded.osu_bytes, &loaded.set_names, read).classic_fallback);
    let plan = Arc::new(make_plan(&map, args.skin.as_deref(), &settings.unscaled_samples(), &loaded.osu_bytes, reader, classic_fallback)?);
    let mut replay = match &args.replay {
        Some(p) => load_replay(p, &map)?,
        None => crate::autoplay::replay(&map),
    };
    let mut play = PlayMode::new(Arc::clone(&map)).with_sounds(Arc::clone(&plan));
    crate::replay_source::apply(&mut play, replay.source(), true);
    let rate = args.rate.unwrap_or(args.mods.rate);
    play.set_rate(rate);
    let lead_in = Playfield::new(Arc::clone(&map)).lead_in_ms().min(0.0);
    let until = args.to;
    if until <= lead_in {
        return Err(format!("--to {until} is not after the lead-in start {lead_in}"));
    }

    let (audio, mut dev) = AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig { sample_rate: SAMPLE_RATE, channels: 2, buffer_frames: 441, output_delay: Duration::ZERO },
    );
    if let Some(m) = &args.audio_music {
        let bytes = std::fs::read(m).map_err(|e| format!("cannot read {}: {e}", m.display()))?;
        audio.load_music(bytes).map_err(|e| format!("the music cannot be played: {e}"))?;
    }
    audio.set_mix_volumes(settings.master, settings.music, settings.effect, settings.hitsound);
    audio.set_rate(rate);
    audio.set_speed_mode(args.extras.speed_mode(rate)).map_err(|e| format!("the speed mode was not set: {e}"))?;
    let (mut player, report) = SoundPlayer::load(&audio, Arc::clone(&plan))?;
    for u in &report.undecodable {
        crate::errsay!("hit sound file that does not decode (plays as silence): {u}");
    }
    // lazer: `FramedBeatmapClock` adds the platform offset (`WINDOWS_BASE_AUDIO_OFFSET`, scaled by the rate) to the track's time to get
    // gameplay time, so the music is heard that much later than the map time says. The real game does the same through `Offsets`.
    // lazer: FramedBeatmapClock.updatePlatformOffset uses zero outside Windows. The archived oracle ran on Windows.
    let fixed_ms = if args.audio_native_offset && !cfg!(windows) { 0.0 } else { LAZER_PLATFORM_OFFSET_MS };
    let tempo_ms = crate::offsets::tempo_offset_ms(rate, audio.speed_mode() == osu_audio::SpeedMode::PreservePitch);
    let offsets = Offsets { fixed_ms: fixed_ms + tempo_ms, ..Offsets::default() };
    audio.seek(offsets.audio_time(lead_in, rate));
    audio.play();
    let clock = audio.clock();

    let mut out: Vec<f32> = Vec::new();
    let mut starts: Vec<u64> = Vec::new();
    let mut gameplay: Vec<f64> = Vec::new();
    let mut events: Vec<TimedSound> = Vec::new();
    let mut input = InputFrame::default();
    let step_ms = args.audio_step;
    let mut step = 0u64;
    loop {
        let (a, b) = (frames_at(step, step_ms), frames_at(step + 1, step_ms));
        // the virtual time of this read, so the audio clock is where the samples are
        dev.set_time_ns((a as u128 * 1_000_000_000 / u128::from(SAMPLE_RATE)) as u64);
        let t = offsets.map_time(clock.now_ms(), rate);
        if t > until {
            break;
        }
        // lazer: the game loop's update at `t` runs a pass for each replay frame it meets and a last one at `t`
        replay.advance(t, |f| {
            input = Replay::input_of(f);
            play.frame(f.time, &input);
        });
        events.clear();
        play.take_sounds(&mut events);
        player.apply(&audio, &events);
        let start = out.len();
        out.resize(start + (b - a) as usize * 2, 0.0);
        dev.pull_into(&mut out[start..]);
        starts.push(a);
        gameplay.push(t);
        step += 1;
    }
    write_wav(path, &out)?;
    let side = path.with_extension("json");
    let doc = json!({
        "kind": "osu-rs-audio-render",
        "sample_rate": SAMPLE_RATE,
        "frames": out.len() / 2,
        "step_ms": step_ms,
        "rate": rate,
        "platform_offset_ms": fixed_ms,
        "tempo_offset_ms": tempo_ms,
        "mods": args.mods.codes(),
        "map_md5": osu_core::golden::md5_hex(&loaded.osu_bytes),
        "music": args.audio_music.is_some(),
        "volumes": { "master": settings.master, "track": settings.music, "hitsound": settings.hitsound, "effect": settings.effect },
        "start_frame": starts,
        "gameplay_ms": gameplay,
    });
    std::fs::write(&side, serde_json::to_string(&doc).map_err(|e| e.to_string())?).map_err(|e| format!("cannot write {}: {e}", side.display()))?;
    crate::say!(
        "audio-render: {} reads, {:.2} s of sound at {rate:.2}x, gameplay {:.0} to {:.0} ms, {} one-shots, {} loops -> {}",
        starts.len(),
        out.len() as f64 / 2.0 / f64::from(SAMPLE_RATE),
        gameplay.first().copied().unwrap_or(0.0),
        gameplay.last().copied().unwrap_or(0.0),
        player.stats.total_shots(),
        player.stats.loops_started,
        path.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_sit_on_the_step_grid() {
        assert_eq!(frames_at(0, 1.0), 0);
        assert_eq!(frames_at(1000, 1.0), 44_100);
        assert_eq!(frames_at(250, 4.0), 44_100);
        // 4 ms is 176.4 frames: the reads are 176 or 177 long and never drift
        let lens: Vec<u64> = (0..1000).map(|i| frames_at(i + 1, 4.0) - frames_at(i, 4.0)).collect();
        assert!(lens.iter().all(|&l| l == 176 || l == 177));
        assert_eq!(lens.iter().sum::<u64>(), frames_at(1000, 4.0));
    }

    #[test]
    fn the_wav_is_a_32_bit_float_stereo_file() {
        let path = std::env::temp_dir().join(format!("osu-rs-audio-render-test-{}.wav", std::process::id()));
        write_wav(&path, &[0.5, -0.5, 0.25, 1.0]).unwrap();
        let b = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).ok();
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(u16::from_le_bytes([b[20], b[21]]), 3, "IEEE float");
        assert_eq!(u16::from_le_bytes([b[22], b[23]]), 2, "stereo");
        assert_eq!(u32::from_le_bytes([b[24], b[25], b[26], b[27]]), SAMPLE_RATE);
        assert_eq!(u32::from_le_bytes([b[40], b[41], b[42], b[43]]), 16, "data bytes");
        assert_eq!(f32::from_le_bytes([b[44], b[45], b[46], b[47]]), 0.5);
        assert_eq!(b.len(), 44 + 16);
    }
}
