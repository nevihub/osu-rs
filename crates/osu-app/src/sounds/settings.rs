//! lazer's audio settings, read from its own `framework.ini` and `game.ini` (read only).
//!
//! Which setting applies to which sound (STRONG: read in the source):
//! - `VolumeUniversal` (framework): `AudioManager.Volume`, everything. The app's master bus.
//! - `VolumeMusic` (framework): `AudioManager.VolumeTrack`, the song. The app's music bus.
//! - `VolumeEffect` (framework): `AudioManager.VolumeSample`, applied to sample stores that ask for the game-wide
//!   adjustments. The skin's hit sample stores do not (`Skin.RecycleSamples`: `applyGlobalAdjustments: false`),
//!   so hit sounds ignore it; the combo break sound (`SampleInfo`, not a hit sample) obeys it.
//! - `HitsoundVolume` (game): `DrawableRuleset.gameplayMixer.Volume`, every hit object's sounds.
//!   `OsuGame.applyConfigMigrations`: a config last written by a version older than 2026.1117 whose
//!   `HitsoundVolume` is the default 0.6 gets the old effect volume instead.
//! - `PositionalHitsoundsLevel` (game): the left-right spread, `DrawableHitObject.CalculateSamplePlaybackBalance`.
//! - `BeatmapHitsounds` (game): whether the map's own sound files take part (`BeatmapSkinProvidingContainer`).
//! - `AlwaysPlayFirstComboBreak` (game): `ComboEffects`.

use std::path::{Path, PathBuf};

/// Everything the sound side takes from lazer's settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioSettings {
    pub master: f32,
    pub music: f32,
    pub effect: f32,
    pub hitsound: f32,
    pub positional: f32,
    pub beatmap_hitsounds: bool,
    pub always_play_first_combo_break: bool,
    /// `AutomaticallyAdjustBeatmapOffset` (game): the loader adjusts the beatmap offset from the last play.
    pub automatically_adjust_beatmap_offset: bool,
}

impl Default for AudioSettings {
    /// lazer's own defaults (`FrameworkConfigManager`, `OsuConfigManager`).
    fn default() -> Self {
        Self { master: 1.0, music: 1.0, effect: 1.0, hitsound: 0.6, positional: 0.2, beatmap_hitsounds: true, always_play_first_combo_break: true, automatically_adjust_beatmap_offset: false }
    }
}

/// `framework.ini` and `game.ini` are `Key = Value` lines.
fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| {
        let (k, v) = l.split_once('=')?;
        (k.trim() == key).then(|| v.trim())
    })
}

fn number(text: &str, key: &str) -> Option<f32> {
    value(text, key)?.parse().ok()
}

fn flag(text: &str, key: &str) -> Option<bool> {
    match value(text, key)? {
        "True" | "true" => Some(true),
        "False" | "false" => Some(false),
        _ => None,
    }
}

/// `2026.624.0-lazer` as lazer's `year * 10000 + monthDay`, as `OsuGame.applyConfigMigrations` computes it.
fn combined_version(raw: &str) -> Option<i64> {
    if raw.len() < 6 {
        return None;
    }
    let mut p = raw.split('.');
    let year: i64 = p.next()?.parse().ok()?;
    let month_day: i64 = p.next()?.parse().ok()?;
    Some(year * 10000 + month_day)
}

impl AudioSettings {
    /// From the text of the two files. A missing key keeps lazer's default.
    pub fn from_text(framework: &str, game: &str) -> Self {
        let d = Self::default();
        let effect = number(framework, "VolumeEffect").unwrap_or(d.effect);
        let mut hitsound = number(game, "HitsoundVolume").unwrap_or(d.hitsound);
        // lazer: a config from before 2026.1117 gets its old effect volume as the hitsound volume.
        if hitsound == 0.6 && value(game, "Version").and_then(combined_version).is_some_and(|v| v < 20261117) {
            hitsound = effect;
        }
        Self {
            master: number(framework, "VolumeUniversal").unwrap_or(d.master),
            music: number(framework, "VolumeMusic").unwrap_or(d.music),
            effect,
            hitsound,
            positional: number(game, "PositionalHitsoundsLevel").unwrap_or(d.positional),
            beatmap_hitsounds: flag(game, "BeatmapHitsounds").unwrap_or(d.beatmap_hitsounds),
            always_play_first_combo_break: flag(game, "AlwaysPlayFirstComboBreak").unwrap_or(d.always_play_first_combo_break),
            automatically_adjust_beatmap_offset: flag(game, "AutomaticallyAdjustBeatmapOffset").unwrap_or(d.automatically_adjust_beatmap_offset),
        }
    }

    /// The `framework.ini` keys this reads.
    pub const FRAMEWORK_KEYS: [&'static str; 3] = ["VolumeUniversal", "VolumeMusic", "VolumeEffect"];
    /// The `game.ini` keys this reads (the file holds a login token: nothing else is taken from it); `Version` is for the hitsound
    /// volume's migration check.
    pub const GAME_KEYS: [&'static str; 6] = ["HitsoundVolume", "PositionalHitsoundsLevel", "BeatmapHitsounds", "AlwaysPlayFirstComboBreak", "AutomaticallyAdjustBeatmapOffset", "Version"];

    /// Reads `<dir>/framework.ini` and `<dir>/game.ini`, only the keys above. Missing files give lazer's defaults.
    pub fn from_dir(dir: &Path) -> Self {
        let framework = osu_library::read_ini_allowlisted(&dir.join("framework.ini"), &Self::FRAMEWORK_KEYS);
        let game = osu_library::read_ini_allowlisted(&dir.join("game.ini"), &Self::GAME_KEYS);
        Self::from_text(&framework, &game)
    }

    /// `%APPDATA%\osu`, where the user's lazer keeps its settings.
    pub fn lazer_dir() -> Option<PathBuf> {
        if osu_skin::lazer_resources::lazer_hidden() {
            return None;
        }
        crate::paths::lazer_data_dir()
    }

    /// The user's settings, or lazer's defaults when there is no lazer folder.
    pub fn load() -> Self {
        Self::lazer_dir().filter(|d| d.is_dir()).map_or_else(Self::default, |d| Self::from_dir(&d))
    }

    /// `--volume`, `--music-volume` and `--effects-volume`: each replaces lazer's value (master is
    /// `VolumeUniversal`, music `VolumeMusic`; effects is both the hitsound volume and the effect volume).
    pub fn with_volumes(mut self, master: Option<f32>, music: Option<f32>, effects: Option<f32>) -> Self {
        if let Some(v) = master {
            self.master = v;
        }
        if let Some(v) = music {
            self.music = v;
        }
        if let Some(v) = effects {
            self.hitsound = v;
            self.effect = v;
        }
        self
    }

    /// The player's own values from osu-rs's settings overlay replace what lazer's `game.ini` holds (`None`: keep lazer's).
    pub fn with_overrides(mut self, positional: Option<f32>, beatmap_hitsounds: Option<bool>, first_combo_break: Option<bool>) -> Self {
        if let Some(v) = positional {
            self.positional = v;
        }
        if let Some(v) = beatmap_hitsounds {
            self.beatmap_hitsounds = v;
        }
        if let Some(v) = first_combo_break {
            self.always_play_first_combo_break = v;
        }
        self
    }

    /// Everything off (`--mute`).
    /// `--hitsound-volume` (or the settings' `HitsoundVolume`): replaces the hit sound volume only.
    pub fn with_hitsound(mut self, hitsound: Option<f32>) -> Self {
        if let Some(v) = hitsound {
            self.hitsound = v;
        }
        self
    }

    /// Control gains live on the mixer. Only the per-object sample volume belongs in a
    /// playback cue. The trace exporter uses the configured gains without an audio engine.
    pub fn unscaled_samples(self) -> Self {
        Self { hitsound: 1.0, effect: 1.0, ..self }
    }

    pub fn update_volumes(&mut self, s: &crate::settings::Settings) {
        self.master = s.master;
        self.music = s.music;
        self.effect = s.sample;
        self.hitsound = s.hitsound;
    }

    pub fn muted(mut self) -> Self {
        self.master = 0.0;
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_files_and_applies_the_hitsound_migration() {
        let framework = "VolumeUniversal = 0.2\nVolumeMusic = 0.28\nVolumeEffect = 0.9\nOther = 1\n";
        let old = "PositionalHitsoundsLevel = 0.3\nBeatmapHitsounds = False\nAutomaticallyAdjustBeatmapOffset = True\nVersion = 2026.624.0-lazer\n";
        let s = AudioSettings::from_text(framework, old);
        assert_eq!((s.master, s.music, s.effect), (0.2, 0.28, 0.9));
        assert_eq!(s.hitsound, 0.9, "old config: the effect volume becomes the hitsound volume");
        assert_eq!((s.positional, s.beatmap_hitsounds, s.always_play_first_combo_break, s.automatically_adjust_beatmap_offset), (0.3, false, true, true));
        // A config from a newer version keeps the default.
        let new = AudioSettings::from_text(framework, "Version = 2026.1203.0-lazer\n");
        assert_eq!(new.hitsound, 0.6);
        // A value the user set is kept.
        assert_eq!(AudioSettings::from_text(framework, "HitsoundVolume = 0.4\nVersion = 2026.624.0-lazer\n").hitsound, 0.4);
        // The overlay's values win over lazer's file.
        let o = s.with_overrides(Some(0.5), Some(true), Some(false));
        assert_eq!((o.positional, o.beatmap_hitsounds, o.always_play_first_combo_break), (0.5, true, false));
        assert_eq!(s.with_overrides(None, None, None), s);
        // Nothing at all: lazer's defaults.
        assert_eq!(AudioSettings::from_text("", ""), AudioSettings::default());
    }
}
