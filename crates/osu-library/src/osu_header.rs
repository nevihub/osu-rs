//! Just enough of a `.osu` text file to list a difficulty. No hit objects.

use osu_core::{SongRow, SongSet};

#[derive(Debug)]
pub(crate) struct Header {
    pub mode: i32,
    pub audio: String,
    pub title: String,
    /// `[Metadata] TitleUnicode:` as `LegacyBeatmapDecoder` reads it, normalized by [`crate::distinct_unicode`]
    /// against `title` (empty when absent or the same text).
    pub title_unicode: String,
    pub artist: String,
    /// `[Metadata] ArtistUnicode:`, normalized against `artist` as `title_unicode` is against `title`.
    pub artist_unicode: String,
    pub creator: String,
    /// `[Metadata] Tags:`
    pub tags: String,
    /// `[Metadata] Source:`
    pub song_source: String,
    pub version: String,
    pub set_id: Option<u64>,
    pub background: String,
    pub bpm: f64,
    /// `PreviewTime` with the format offset applied; `None` when absent or negative.
    pub preview_time_ms: Option<i64>,
    /// lazer `BeatmapInfo.Length`: last object end time minus first object start time, 0 with no objects.
    pub length_ms: f64,
    /// lazer `BeatmapDifficulty` (`[Difficulty]`), clamped as `LegacyBeatmapDecoder.applyDifficultyRestrictions` does.
    pub approach_rate: f32,
    pub circle_size: f32,
    pub overall_difficulty: f32,
    pub drain_rate: f32,
}

impl Header {
    /// What the set shows, from its first difficulty's header.
    pub fn info(&self) -> SongSet {
        SongSet {
            title: (&self.title).into(),
            title_unicode: (&self.title_unicode).into(),
            artist: (&self.artist).into(),
            artist_unicode: (&self.artist_unicode).into(),
            creator: (&self.creator).into(),
            online_id: self.set_id,
            tags: (&self.tags).into(),
            song_source: (&self.song_source).into(),
            ..Default::default()
        }
    }

    /// The row of the difficulty in the file `bytes`.
    pub fn row(self, bytes: &[u8]) -> SongRow {
        SongRow {
            name: self.version.into(),
            audio_file: self.audio.into(),
            background_file: self.background.into(),
            length_ms: self.length_ms,
            bpm: self.bpm,
            star_rating: None,
            // lazer's `MD5Hash` of the file: the star rater and the md5 lookups (collections, scores) need it
            md5: Some(format!("{:x}", md5::compute(bytes)).into()),
            last_played_ms: None,
            preview_time_ms: self.preview_time_ms,
            approach_rate: self.approach_rate,
            circle_size: self.circle_size,
            overall_difficulty: self.overall_difficulty,
            drain_rate: self.drain_rate,
            rare: None,
        }
    }
}

impl Default for Header {
    fn default() -> Self {
        Header {
            mode: 0,
            audio: String::new(),
            title: String::new(),
            title_unicode: String::new(),
            artist: String::new(),
            artist_unicode: String::new(),
            creator: String::new(),
            tags: String::new(),
            song_source: String::new(),
            version: String::new(),
            set_id: None,
            background: String::new(),
            bpm: 0.0,
            preview_time_ms: None,
            length_ms: 0.0,
            approach_rate: 5.0,
            circle_size: 5.0,
            overall_difficulty: 5.0,
            drain_rate: 5.0,
        }
    }
}

pub(crate) fn parse(bytes: &[u8]) -> Header {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut h = Header::default();
    let mut section = "";
    let mut have_bpm = false;
    let mut have_ar = false;
    let mut slider_multiplier = 1.4f64;
    // (time, beat length, uninherited) of every timing line, and (start, end_or_slider_parts) of objects.
    let mut timing: Vec<(f64, f64, bool)> = Vec::new();
    let mut objects: Vec<Obj> = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = &line[1..line.len() - 1];
            continue;
        }
        match section {
            "General" | "Metadata" => {
                let Some((k, v)) = line.split_once(':') else { continue };
                let (k, v) = (k.trim(), v.trim());
                match k {
                    "Mode" => h.mode = v.parse().unwrap_or(0),
                    "AudioFilename" => h.audio = v.to_string(),
                    "PreviewTime" => h.preview_time_ms = v.parse::<i64>().ok().filter(|t| *t >= 0),
                    "Title" => h.title = v.to_string(),
                    // lazer: LegacyBeatmapDecoder.handleMetadata: `TitleUnicode`/`ArtistUnicode` of `[Metadata]`
                    "TitleUnicode" => h.title_unicode = v.to_string(),
                    "Artist" => h.artist = v.to_string(),
                    "ArtistUnicode" => h.artist_unicode = v.to_string(),
                    "Creator" => h.creator = v.to_string(),
                    "Tags" => h.tags = v.to_string(),
                    "Source" => h.song_source = v.to_string(),
                    "Version" => h.version = v.to_string(),
                    "BeatmapSetID" => h.set_id = v.parse().ok().filter(|&n: &u64| n > 0),
                    _ => {}
                }
            }
            "Difficulty" => {
                // lazer: LegacyBeatmapDecoder.handleDifficulty
                if let Some((k, v)) = line.split_once(':') {
                    let v = v.trim();
                    match k.trim() {
                        "SliderMultiplier" => {
                            if let Ok(m) = v.parse::<f64>() {
                                slider_multiplier = m;
                            }
                        }
                        "HPDrainRate" => h.drain_rate = v.parse().unwrap_or(h.drain_rate),
                        "CircleSize" => h.circle_size = v.parse().unwrap_or(h.circle_size),
                        "OverallDifficulty" => {
                            h.overall_difficulty = v.parse().unwrap_or(h.overall_difficulty);
                            if !have_ar {
                                h.approach_rate = h.overall_difficulty;
                            }
                        }
                        "ApproachRate" => {
                            h.approach_rate = v.parse().unwrap_or(h.approach_rate);
                            have_ar = true;
                        }
                        _ => {}
                    }
                }
            }
            "HitObjects" => {
                if let Some(o) = parse_object(line) {
                    objects.push(o);
                }
            }
            "Events" => {
                if h.background.is_empty() {
                    let mut f = line.split(',');
                    let kind = f.next().map(str::trim);
                    if let (true, Some(name)) = (kind == Some("0") || kind == Some("Background"), f.nth(1)) {
                        h.background = name.trim().trim_matches('"').to_string();
                    }
                }
            }
            "TimingPoints" => {
                let f: [Option<&str>; 7] = fields(line);
                if let (Some(t), Some(b)) = (
                    f[0].and_then(|s| s.trim().parse::<f64>().ok()),
                    f[1].and_then(|s| s.trim().parse::<f64>().ok()),
                ) {
                    let unin = f[6].map(|s| s.trim().starts_with('1')).unwrap_or(true);
                    timing.push((t, b, unin));
                }
                if have_bpm {
                    continue;
                }
                let uninherited = f[6].map(|s| s.trim() != "0").unwrap_or(true);
                let bl = f[1].and_then(|s| s.trim().parse::<f64>().ok()).filter(|&b| b > 0.0);
                if let (true, Some(bl)) = (uninherited, bl) {
                    h.bpm = 60000.0 / bl;
                    have_bpm = true;
                }
            }
            _ => {}
        }
    }
    // lazer: LegacyBeatmapDecoder.applyDifficultyRestrictions (osu!standard: circle size 0..10 too)
    for v in [&mut h.drain_rate, &mut h.circle_size, &mut h.overall_difficulty, &mut h.approach_rate] {
        *v = v.clamp(0.0, 10.0);
    }
    h.length_ms = playable_length(&objects, &timing, slider_multiplier.clamp(0.4, 3.6));
    // lazer: LegacyBeatmapDecoder moves every time of a file older than format version 5 by 24 ms.
    let first = text.lines().next().unwrap_or("").trim();
    let version: u32 = first.strip_prefix("osu file format v").and_then(|n| n.trim().parse().ok()).unwrap_or(14);
    if version < 5 {
        h.preview_time_ms = h.preview_time_ms.map(|t| t + 24);
    }
    // No distinct original (absent, or the file repeats the romanised text): store empty, which every
    // display/search fallback treats as the romanised text (see `BeatmapSet::title_unicode`).
    h.title_unicode = crate::distinct_unicode(std::mem::take(&mut h.title_unicode), &h.title);
    h.artist_unicode = crate::distinct_unicode(std::mem::take(&mut h.artist_unicode), &h.artist);
    h
}

enum Obj {
    Fixed { start: f64, end: f64 },
    Slider { start: f64, length: f64, slides: f64 },
}

/// The first `N` comma separated fields of `line` (`None` past the last one), without allocating.
fn fields<const N: usize>(line: &str) -> [Option<&str>; N] {
    let mut out = [None; N];
    for (slot, f) in out.iter_mut().zip(line.split(',')) {
        *slot = Some(f);
    }
    out
}

fn parse_object(line: &str) -> Option<Obj> {
    let f: [Option<&str>; 8] = fields(line);
    let start: f64 = f[2]?.trim().parse().ok()?;
    let kind: i32 = f[3]?.trim().parse().ok()?;
    if kind & 2 != 0 {
        let slides: f64 = f[6]?.trim().parse().ok()?;
        let length: f64 = f[7]?.trim().parse().ok()?;
        Some(Obj::Slider { start, length, slides })
    } else if kind & 8 != 0 {
        let end: f64 = f[5]?.trim().parse().ok()?;
        Some(Obj::Fixed { start, end: end.max(start) })
    } else {
        Some(Obj::Fixed { start, end: start })
    }
}

/// lazer: IBeatmap.cs BeatmapExtensions.CalculatePlayableLength / CalculatePlayableBounds.
/// shortcut: slider duration uses the `pixelLength` field as `Path.Distance` (lazer sets the
/// expected distance from it) and the `.osu` lines are not re-sorted; upgrade if a map with
/// a zero or wrong pixel length shows a wrong length.
fn playable_length(objects: &[Obj], timing: &[(f64, f64, bool)], slider_multiplier: f64) -> f64 {
    let Some(first) = objects.first() else { return 0.0 };
    let first_start = match first {
        Obj::Fixed { start, .. } | Obj::Slider { start, .. } => *start,
    };
    let mut ts: Vec<(f64, f64, bool)> = timing.to_vec();
    ts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let uninherited: Vec<(f64, f64)> = ts.iter().filter(|p| p.2).map(|p| (p.0, p.1)).collect();
    // lazer: ControlPointInfo.TimingPointAt falls back to the first point, DEFAULT beat length 1000.
    // The points are sorted by time, so the last one at or before `t` is found by a binary search.
    let beat_length_at = |t: f64| -> f64 {
        let k = uninherited.partition_point(|p| p.0 <= t);
        match k.checked_sub(1) {
            Some(k) => uninherited[k].1,
            None => uninherited.first().map_or(1000.0, |p| p.1),
        }
    };
    // lazer: LegacyBeatmapDecoder.handleTimingControlPoint speedMultiplier, DifficultyControlPoint clamp 0.1..10.
    let sv_at = |t: f64| -> f64 {
        let k = ts.partition_point(|p| p.0 <= t);
        let sv = match k.checked_sub(1) {
            Some(k) if ts[k].1 < 0.0 => 100.0 / -ts[k].1,
            _ => 1.0,
        };
        sv.clamp(0.1, 10.0)
    };
    let mut last = f64::MIN;
    for o in objects {
        let end = match *o {
            Obj::Fixed { end, .. } => end,
            Obj::Slider { start, length, slides } => {
                // lazer: Slider.ApplyDefaultsToSelf Velocity, GetPrecisionAdjustedBeatLength (osu)
                let bpm_mult = (((-(-100.0 / sv_at(start))) as f32).clamp(10.0, 1000.0) as f64) / 100.0;
                let velocity = 100.0 * slider_multiplier / (beat_length_at(start) * bpm_mult);
                start + slides * length / velocity
            }
        };
        last = last.max(end);
    }
    last - first_start
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unicode_titles_are_parsed_distinct_kept_and_equal_or_missing_dropped() {
        // lazer: LegacyBeatmapDecoder.handleMetadata reads `TitleUnicode`/`ArtistUnicode` verbatim;
        // here an original equal to the romanised text (or absent) is empty, the fallback those readers use.
        let h = parse("osu file format v14\n[Metadata]\nTitle:Romaji Song\nTitleUnicode:\u{539f}\u{672c}\u{8a9e} \u{30c6}\nArtist:Romaji Artist\nArtistUnicode:\u{539f}\u{624b}\nCreator:C\nVersion:V\n".as_bytes());
        assert_eq!(h.title_unicode, "\u{539f}\u{672c}\u{8a9e} \u{30c6}");
        assert_eq!(h.artist_unicode, "\u{539f}\u{624b}");

        let h = parse(b"osu file format v14\n[Metadata]\nTitle:Same\nTitleUnicode:Same\nArtist:Same\nArtistUnicode:Same\n");
        assert!(h.title_unicode.is_empty() && h.artist_unicode.is_empty(), "an original repeating the romanised text is no distinct original");

        let h = parse(b"osu file format v14\n[Metadata]\nTitle:T\nArtist:A\n");
        assert!(h.title_unicode.is_empty() && h.artist_unicode.is_empty(), "absent unicode fields are empty");
    }

    #[test]
    fn difficulty_settings_follow_the_legacy_decoder() {
        // lazer: LegacyBeatmapDecoder.handleDifficulty: AR follows OD until the file names an AR; clamped to 0..10; missing keys stay 5
        let h = parse(b"osu file format v14\n[Difficulty]\nHPDrainRate:6.5\nCircleSize:4.2\nOverallDifficulty:8\n");
        assert_eq!((h.drain_rate, h.circle_size, h.overall_difficulty, h.approach_rate), (6.5, 4.2, 8.0, 8.0));
        let h = parse(b"osu file format v14\n[Difficulty]\nApproachRate:9.3\nOverallDifficulty:7\n");
        assert_eq!((h.approach_rate, h.overall_difficulty, h.drain_rate, h.circle_size), (9.3, 7.0, 5.0, 5.0));
        let h = parse(b"osu file format v14\n[Difficulty]\nApproachRate:11\nCircleSize:-2\n");
        assert_eq!((h.approach_rate, h.circle_size), (10.0, 0.0));
        let h = parse(b"osu file format v14\n");
        assert_eq!((h.approach_rate, h.circle_size, h.overall_difficulty, h.drain_rate), (5.0, 5.0, 5.0, 5.0));
    }

    #[test]
    fn length_with_slider() {
        let osu = "osu file format v14
[Difficulty]
SliderMultiplier:1.0
[TimingPoints]
0,500,4,1,0,100,1,0
[HitObjects]
10,10,1000,1,0
10,10,2000,2,0,L|110:10,2,100
";
        let h = parse(osu.as_bytes());
        // velocity = 100*1/500 = 0.2 px/ms; 2 slides * 100px = 1000 ms; end 3000; length 2000.
        assert!((h.length_ms - 2000.0).abs() < 1e-9, "{}", h.length_ms);
    }

    #[test]
    fn length_with_inherited_sv_and_spinner() {
        let osu = "osu file format v14
[Difficulty]
SliderMultiplier:1.0
[TimingPoints]
0,500,4,1,0,100,1,0
1500,-50,4,1,0,100,0,0
[HitObjects]
10,10,1000,1,0
10,10,2000,2,0,L|110:10,1,100
256,192,2400,12,0,5000
";
        let h = parse(osu.as_bytes());
        assert!((h.length_ms - 4000.0).abs() < 1e-9, "{}", h.length_ms);
        let osu2 = osu.replace(",12,0,5000
", ",12,0,2600
");
        // slider velocity x2 -> 250 ms; ends 2250; spinner ends 2600
        assert!((parse(osu2.as_bytes()).length_ms - 1600.0).abs() < 1e-9);
    }

    #[test]
    fn no_objects_is_zero() {
        assert_eq!(parse(b"osu file format v14
[HitObjects]
").length_ms, 0.0);
    }

    /// The earlier implementation, kept to compare against.
    fn old_playable_length(objects: &[Obj], timing: &[(f64, f64, bool)], slider_multiplier: f64) -> f64 {
        let Some(first) = objects.first() else { return 0.0 };
        let first_start = match first {
            Obj::Fixed { start, .. } | Obj::Slider { start, .. } => *start,
        };
        let mut ts: Vec<(f64, f64, bool)> = timing.to_vec();
        ts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let beat_length_at = |t: f64| -> f64 {
            let mut found = None;
            for p in ts.iter().filter(|p| p.2) {
                if p.0 <= t {
                    found = Some(p.1);
                } else if found.is_none() {
                    found = Some(p.1);
                    break;
                } else {
                    break;
                }
            }
            found.unwrap_or(1000.0)
        };
        let sv_at = |t: f64| -> f64 {
            let mut sv = 1.0;
            for p in ts.iter() {
                if p.0 <= t {
                    sv = if p.1 < 0.0 { 100.0 / -p.1 } else { 1.0 };
                } else {
                    break;
                }
            }
            sv.clamp(0.1, 10.0)
        };
        let mut last = f64::MIN;
        for o in objects {
            let end = match *o {
                Obj::Fixed { end, .. } => end,
                Obj::Slider { start, length, slides } => {
                    let bpm_mult = (((-(-100.0 / sv_at(start))) as f32).clamp(10.0, 1000.0) as f64) / 100.0;
                    let velocity = 100.0 * slider_multiplier / (beat_length_at(start) * bpm_mult);
                    start + slides * length / velocity
                }
            };
            last = last.max(end);
        }
        last - first_start
    }

    fn old_parse_object(line: &str) -> Option<Obj> {
        let f: Vec<&str> = line.split(',').collect();
        let start: f64 = f.get(2)?.trim().parse().ok()?;
        let kind: i32 = f.get(3)?.trim().parse().ok()?;
        if kind & 2 != 0 {
            let slides: f64 = f.get(6)?.trim().parse().ok()?;
            let length: f64 = f.get(7)?.trim().parse().ok()?;
            Some(Obj::Slider { start, length, slides })
        } else if kind & 8 != 0 {
            let end: f64 = f.get(5)?.trim().parse().ok()?;
            Some(Obj::Fixed { start, end: end.max(start) })
        } else {
            Some(Obj::Fixed { start, end: start })
        }
    }

    fn same(a: &Option<Obj>, b: &Option<Obj>) -> bool {
        match (a, b) {
            (None, None) => true,
            (Some(Obj::Fixed { start: s1, end: e1 }), Some(Obj::Fixed { start: s2, end: e2 })) => s1 == s2 && e1 == e2,
            (Some(Obj::Slider { start: s1, length: l1, slides: n1 }), Some(Obj::Slider { start: s2, length: l2, slides: n2 })) => s1 == s2 && l1 == l2 && n1 == n2,
            _ => false,
        }
    }

    /// A small deterministic generator (no rand crate here).
    fn next(state: &mut u64) -> u64 {
        *state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        *state >> 33
    }

    #[test]
    fn the_linear_length_equals_the_scan_on_random_maps() {
        let mut st = 7u64;
        for _ in 0..400 {
            let n_timing = (next(&mut st) % 40) as usize;
            let timing: Vec<(f64, f64, bool)> = (0..n_timing)
                .map(|_| {
                    let t = (next(&mut st) % 200) as f64 * 100.0 - 500.0;
                    let unin = next(&mut st).is_multiple_of(3);
                    let b = if unin { 200.0 + (next(&mut st) % 600) as f64 } else { -(10.0 + (next(&mut st) % 400) as f64) };
                    (t, b, unin)
                })
                .collect();
            let n_obj = (next(&mut st) % 60) as usize;
            let objects: Vec<Obj> = (0..n_obj)
                .map(|_| {
                    let start = (next(&mut st) % 20_000) as f64 - 300.0;
                    if next(&mut st).is_multiple_of(2) {
                        Obj::Slider { start, length: (next(&mut st) % 500) as f64, slides: 1.0 + (next(&mut st) % 4) as f64 }
                    } else {
                        Obj::Fixed { start, end: start + (next(&mut st) % 3000) as f64 }
                    }
                })
                .collect();
            let m = 0.4 + (next(&mut st) % 30) as f64 / 10.0;
            assert_eq!(playable_length(&objects, &timing, m).to_bits(), old_playable_length(&objects, &timing, m).to_bits());
        }
    }

    #[test]
    fn the_field_parser_equals_the_vec_parser() {
        for line in [
            "10,10,1000,1,0", "10,10,2000,2,0,L|110:10,2,100", "256,192,2400,12,0,5000", "256,192,2400,12,0", "1,2", "", ",,,", "a,b,c,d",
            " 1, 2, 3000 , 5 ,0", "1,1,5,2,0,L|1:1,x,100", "1,1,5,2,0,L|1:1,1", "1,1,5,8,0,4",
        ] {
            assert!(same(&parse_object(line), &old_parse_object(line)), "{line:?}");
        }
    }
}
