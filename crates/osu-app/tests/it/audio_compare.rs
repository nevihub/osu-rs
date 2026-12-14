//! The music and the spinning loop against lazer's own sound (`tools/audio-compare`): `osu-app --audio-wav` renders a play to a WAV with no
//! device, and the numbers are compared with `reference/golden/audio-compare.json`, which `tools/audio-compare/make_golden.py` made from lazer's
//! `ui-tree player --audio-wav` (two identical runs, then written).
//!
//! - the music (mix minus the hit sounds, mono) starts where lazer's does: the platform offset (`WINDOWS_BASE_AUDIO_OFFSET`, 15 ms) and the mp3 decoder
//!   delay are lazer's, and plays as loud: lazer's `global_track_volume_adjust` (0.8) is applied. Compared at three windows by correlation, lag and gain.
//! - the spinning loop is cut when the spinner is judged (`DrawableHitObject.updateState` clears the children's transforms, the loop's volume is back
//!   to 0): the level of the 150 to 1000 Hz band in 20 ms windows around the end of spinner_heavy's spinner follows lazer's.
//!
//! Needs `reference/maps/audio-samples/sample.mp3` and the golden; a test without them fails (`OSU_RS_ALLOW_SKIP=1` skips).

use crate::common::{golden, missing, read_json, root};
use std::path::Path;


struct Render {
    /// Interleaved stereo.
    data: Vec<f32>,
    start_frame: Vec<f64>,
    gameplay_ms: Vec<f64>,
}

impl Render {
    /// The frame where the read that saw gameplay time `t` starts (the tool's `cut`: linear between reads).
    fn frame_at(&self, t: f64) -> usize {
        let g = &self.gameplay_ms;
        let i = g.partition_point(|&x| x <= t).clamp(1, g.len() - 1);
        let (g0, g1, f0, f1) = (g[i - 1], g[i], self.start_frame[i - 1], self.start_frame[i]);
        (f0 + (f1 - f0) * (t - g0) / (g1 - g0)).round() as usize
    }

    fn mono(&self, f0: usize, n: usize) -> Vec<f32> {
        (f0..f0 + n).map(|f| (self.data[2 * f] + self.data[2 * f + 1]) * 0.5).collect()
    }
}

fn render(dir: &Path, name: &str, map: &str, extra: &[&str], to: u32) -> Render {
    let root = root();
    let wav = dir.join(format!("{name}.wav"));
    // The golden's volumes are the oracle host's: `UiGame` extends `OsuGameBase`, whose framework volumes are the
    // framework defaults (1.0; `OsuGame.GetFrameworkConfigDefaults`' 0.6 overrides are `OsuGame`'s alone, and
    // `HitsoundVolume` is 0.6 in `OsuConfigManager` either way). Pin them here so the renders compare at the
    // golden's levels whatever the game's own defaults are.
    let (mut game, _settings) = crate::common::game_command_with(r#"{"presentation":"lazer","volume_master":1.0,"volume_music":1.0,"volume_sample":1.0,"volume_hitsound":0.6}"#);
    let out = game
        .current_dir(&root)
        .args(["--mute", "--osu", root.join("reference/maps").join(map).to_str().unwrap(), "--skin", "argon", "--audio-wav", wav.to_str().unwrap()])
        .args(["--audio-step", "1", "--to", &to.to_string()])
        .args(extra)
        .output()
        .expect("run osu-app");
    assert!(out.status.success(), "osu-app --audio-wav failed: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    let bytes = std::fs::read(&wav).unwrap();
    assert_eq!(&bytes[0..4], b"RIFF");
    let data: Vec<f32> = bytes[44..].as_chunks::<4>().0.iter().map(|c| f32::from_le_bytes(*c)).collect();
    let side = read_json(&wav.with_extension("json"));
    let native = extra.contains(&"--audio-native-offset");
    assert_eq!(side["platform_offset_ms"].as_f64(), Some(if native && !cfg!(windows) { 0.0 } else { 15.0 }));
    let nums = |k: &str| side[k].as_array().unwrap().iter().map(|v| v.as_f64().unwrap_or(f64::NAN)).collect::<Vec<f64>>();
    Render { data, start_frame: nums("start_frame"), gameplay_ms: nums("gameplay_ms") }
}


#[test]
fn native_comparison_uses_the_hosts_platform_offset() {
    let dir = tempfile::tempdir().unwrap();
    render(dir.path(), "native", "snd_sets.osu", &["--audio-native-offset"], 100);
}

#[test]
fn the_music_starts_and_sounds_as_lazers_does() {
    let Some(g) = golden("reference/golden/audio-compare.json") else { return };
    let mp3 = root().join("reference/maps/audio-samples/sample.mp3");
    if !mp3.exists() && missing(&format!("{} is missing", mp3.display())) {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mp3 = mp3.to_str().unwrap();
    // the music is the mix minus the same play with the music silent (it still plays, so the clock is the same)
    let mix = render(dir.path(), "mix", "snd_sets.osu", &["--audio-music", mp3], 8500);
    let hits = render(dir.path(), "hits", "snd_sets.osu", &["--audio-music", mp3, "--music-volume", "0"], 8500);
    for probe in g["music"]["probes"].as_array().unwrap() {
        let t = probe["gameplay_ms"].as_f64().unwrap();
        let want: Vec<f32> = probe["samples"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
        let n = want.len();
        // ours with a margin of 64 frames each side, to look for the best lag
        let pad = 64usize;
        let (fm, fh) = (mix.frame_at(t), hits.frame_at(t));
        let ours: Vec<f32> = mix.mono(fm - pad, n + 2 * pad).iter().zip(hits.mono(fh - pad, n + 2 * pad)).map(|(m, h)| m - h).collect();
        let dot = |lag: i64| -> f64 { (0..n).map(|i| f64::from(want[i]) * f64::from(ours[(i as i64 + pad as i64 + lag) as usize])).sum() };
        let energy = |lag: i64| -> f64 { (0..n).map(|i| f64::from(ours[(i as i64 + pad as i64 + lag) as usize]).powi(2)).sum() };
        let want_energy: f64 = want.iter().map(|&x| f64::from(x).powi(2)).sum();
        let best = (-(pad as i64)..=pad as i64).max_by(|&a, &b| dot(a).partial_cmp(&dot(b)).unwrap()).unwrap();
        let corr = dot(best) / (want_energy * energy(best)).sqrt();
        let gain = (energy(best) / want_energy).sqrt();
        println!("music at {t} ms: best lag {best} frames, correlation {corr:.5}, gain {gain:.4}");
        // the oracle's stepped clock has a phase of one 1 ms step against the audio it reads (README of tools/audio-compare: below the step is not a
        // finding; lazer's clock is a step ahead of its own audio from the first second on); before the fix the music was 15 ms (661 frames) early
        assert!(best.abs() <= 45, "the music at {t} ms is {best} frames ({:.2} ms) from lazer's", best as f64 / 44.1);
        assert!(corr > 0.995, "the music at {t} ms has correlation {corr} with lazer's");
        assert!((gain - 1.0).abs() < 0.01, "the music at {t} ms is {gain}x lazer's level");
    }
}

/// Mean square of the 150 to 1000 Hz part of 882 frames in dB: the DFT bins 3 to 20 (50 Hz apart), as `make_golden.py`'s `band_db`.
fn band_db(x: &[f32]) -> f64 {
    let n = 882usize;
    let mut p = 0.0;
    for k in 3..=20 {
        let (mut re, mut im) = (0.0f64, 0.0f64);
        for (i, &s) in x.iter().take(n).enumerate() {
            let a = -2.0 * std::f64::consts::PI * (k * i) as f64 / n as f64;
            re += f64::from(s) * a.cos();
            im += f64::from(s) * a.sin();
        }
        p += re * re + im * im;
    }
    10.0 * (2.0 * p / (n * n) as f64).max(1e-12).log10()
}

#[test]
fn the_spinning_loop_is_cut_when_the_spinner_ends_as_in_lazer() {
    let Some(g) = golden("reference/golden/audio-compare.json") else { return };
    let dir = tempfile::tempdir().unwrap();
    let sp = &g["spinner"];
    let first = sp["first_window_ms"].as_f64().unwrap();
    let step = sp["window_ms"].as_f64().unwrap();
    let want: Vec<f64> = sp["db"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect();
    let end = sp["spinner_end_ms"].as_f64().unwrap();
    let r = render(dir.path(), "spinner", sp["map"].as_str().unwrap(), &[], 46800);
    let mut worst = (0.0f64, 0.0f64);
    let mut line = String::new();
    for (i, &w) in want.iter().enumerate() {
        let t = first + step * i as f64;
        let f0 = r.frame_at(t);
        let ours = band_db(&r.mono(f0, 882));
        line += &format!("{:.0}:{ours:.0}/{w:.0} ", t - end);
        // below -70 dB nothing is heard (and the level is a tail of another sound)
        if w > -70.0 || ours > -70.0 {
            let d = (ours - w).abs();
            if d > worst.0 {
                worst = (d, t - end);
            }
        }
        // once the spinner has ended the loop is gone in lazer: the band holds only the tails of the hit sounds
        if t >= end + 140.0 {
            assert!(ours < -60.0, "{} ms after the spinner ended its loop still sounds: {ours} dB (lazer {w} dB)\n{line}", t - end);
        }
    }
    println!("{line}\nlargest difference {:.1} dB at {} ms from the end", worst.0, worst.1);
    assert!(worst.0 < 6.0, "the spinner's band differs from lazer's by {:.1} dB at {} ms from its end\n{line}", worst.0, worst.1);
}
