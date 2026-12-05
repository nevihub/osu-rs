//! Just enough of a `.osu` text file to list a difficulty. No hit objects.

#[derive(Debug, Default)]
pub(crate) struct Header {
    pub mode: i32,
    pub audio: String,
    pub title: String,
    pub artist: String,
    pub creator: String,
    pub version: String,
    pub set_id: Option<u64>,
    pub background: String,
    pub bpm: f64,
    /// `PreviewTime` with the format offset applied; `None` when absent or negative.
    pub preview_time_ms: Option<i64>,
    /// lazer `BeatmapInfo.Length`: last object end time minus first object start time, 0 with no objects.
    pub length_ms: f64,
}

pub(crate) fn parse(bytes: &[u8]) -> Header {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut h = Header::default();
    let mut section = "";
    let mut have_bpm = false;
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
                    "Artist" => h.artist = v.to_string(),
                    "Creator" => h.creator = v.to_string(),
                    "Version" => h.version = v.to_string(),
                    "BeatmapSetID" => h.set_id = v.parse().ok().filter(|&n: &u64| n > 0),
                    _ => {}
                }
            }
            "Difficulty" => {
                if let Some((k, v)) = line.split_once(':')
                    && k.trim() == "SliderMultiplier"
                    && let Ok(m) = v.trim().parse::<f64>()
                {
                    slider_multiplier = m;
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
                let f: Vec<&str> = line.split(',').collect();
                if let (Some(t), Some(b)) = (
                    f.first().and_then(|s| s.trim().parse::<f64>().ok()),
                    f.get(1).and_then(|s| s.trim().parse::<f64>().ok()),
                ) {
                    let unin = f.get(6).map(|s| s.trim().starts_with('1')).unwrap_or(true);
                    timing.push((t, b, unin));
                }
                if have_bpm {
                    continue;
                }
                let uninherited = f.get(6).map(|s| s.trim() != "0").unwrap_or(true);
                let bl = f.get(1).and_then(|s| s.trim().parse::<f64>().ok()).filter(|&b| b > 0.0);
                if let (true, Some(bl)) = (uninherited, bl) {
                    h.bpm = 60000.0 / bl;
                    have_bpm = true;
                }
            }
            _ => {}
        }
    }
    h.length_ms = playable_length(&objects, &timing, slider_multiplier.clamp(0.4, 3.6));
    // lazer: LegacyBeatmapDecoder moves every time of a file older than format version 5 by 24 ms.
    let first = text.lines().next().unwrap_or("").trim();
    let version: u32 = first.strip_prefix("osu file format v").and_then(|n| n.trim().parse().ok()).unwrap_or(14);
    if version < 5 {
        h.preview_time_ms = h.preview_time_ms.map(|t| t + 24);
    }
    h
}

enum Obj {
    Fixed { start: f64, end: f64 },
    Slider { start: f64, length: f64, slides: f64 },
}

fn parse_object(line: &str) -> Option<Obj> {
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
    // lazer: ControlPointInfo.TimingPointAt falls back to the first point, DEFAULT beat length 1000.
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
    // lazer: LegacyBeatmapDecoder.handleTimingControlPoint speedMultiplier, DifficultyControlPoint clamp 0.1..10.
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
}
