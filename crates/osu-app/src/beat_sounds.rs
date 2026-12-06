//! The sounds that play on the beat: Nightcore's drum pattern and Target Practice's metronome.
//!
//! The beats are `osu_core::nightcore_events` and `metronome_events` (STRONG: read from lazer's `BeatSyncedContainer`, no oracle
//! output as they are frame events). The game plays each one when the clock passes it; a seek or a restart moves the cursor, and a
//! pause plays nothing.

use crate::lazer_select::SampleBank;
use osu_audio::AudioEngine;
use osu_core::{BeatEvent, BeatSample, PlayableBeatmap};
use osu_lazer::song_select::host::HostSample;

/// A beat further behind the clock than this is not played (a long frame or a seek landed past it).
const LATE_MS: f64 = 100.0;

pub struct BeatSounds {
    events: Vec<BeatEvent>,
    cursor: usize,
    last_t: f64,
    bank: SampleBank,
}

impl BeatSounds {
    /// `None` when neither mod is on.
    pub fn new(map: &PlayableBeatmap, nightcore: bool, metronome: bool) -> Option<BeatSounds> {
        if !nightcore && !metronome {
            return None;
        }
        let dir = crate::skin::asset_dir();
        let end = map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max);
        let mut events = Vec::new();
        if nightcore {
            events.extend(osu_core::nightcore_events(&map.control_points, map.difficulty.slider_tick_rate, 0.0, end));
        }
        if metronome && let Some(first) = map.objects.first() {
            events.extend(osu_core::metronome_events(&map.control_points, first.start_time, end));
        }
        events.sort_by(|a, b| a.time.total_cmp(&b.time));
        Some(BeatSounds { events, cursor: 0, last_t: f64::NEG_INFINITY, bank: SampleBank::new(dir) })
    }

    /// Reads the samples now so the first beat costs nothing.
    pub fn preload(&mut self, audio: &AudioEngine) {
        for n in ["Gameplay/nightcore-hat", "Gameplay/nightcore-clap", "Gameplay/nightcore-kick", "Gameplay/nightcore-finish", "Gameplay/catch-banana"] {
            if self.events.iter().any(|e| name_of(e.sample).0 == n) {
                self.bank.preload(audio, n);
            }
        }
    }

    /// Plays the beats between the last call and map time `t`.
    pub fn tick(&mut self, audio: &AudioEngine, t: f64, paused: bool) {
        // a seek or a restart: the clock went back, or jumped further than a frame
        if t < self.last_t || t - self.last_t > 1000.0 {
            self.cursor = self.events.partition_point(|e| e.time < t);
        }
        self.last_t = t;
        if paused {
            return;
        }
        while let Some(e) = self.events.get(self.cursor) {
            if e.time > t {
                break;
            }
            self.cursor += 1;
            if t - e.time <= LATE_MS {
                let (name, frequency) = name_of(e.sample);
                self.bank.play(audio, &HostSample { name: name.to_string(), frequency, volume: 1.0, balance: 0.0 });
            }
        }
    }
}

fn name_of(s: BeatSample) -> (&'static str, f64) {
    match s {
        BeatSample::NightcoreHat => ("Gameplay/nightcore-hat", 1.0),
        BeatSample::NightcoreClap => ("Gameplay/nightcore-clap", 1.0),
        BeatSample::NightcoreKick => ("Gameplay/nightcore-kick", 1.0),
        BeatSample::NightcoreFinish => ("Gameplay/nightcore-finish", 1.0),
        // lazer: MetronomeBeat plays the first beat of a bar at frequency 1 and the others at 0.5
        BeatSample::Metronome { accent } => ("Gameplay/catch-banana", if accent { 1.0 } else { 0.5 }),
    }
}
