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
}

pub(crate) fn parse(bytes: &[u8]) -> Header {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
    let mut h = Header::default();
    let mut section = "";
    let mut have_bpm = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            section = &line[1..line.len() - 1];
            if section == "HitObjects" {
                break;
            }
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
            "Events" => {
                if h.background.is_empty() {
                    let mut f = line.split(',');
                    let kind = f.next().map(str::trim);
                    if let (true, Some(name)) = (kind == Some("0") || kind == Some("Background"), f.nth(1)) {
                        h.background = name.trim().trim_matches('"').to_string();
                    }
                }
            }
            "TimingPoints" if !have_bpm => {
                let f: Vec<&str> = line.split(',').collect();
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
    // lazer: LegacyBeatmapDecoder moves every time of a file older than format version 5 by 24 ms.
    let first = text.lines().next().unwrap_or("").trim();
    let version: u32 = first.strip_prefix("osu file format v").and_then(|n| n.trim().parse().ok()).unwrap_or(14);
    if version < 5 {
        h.preview_time_ms = h.preview_time_ms.map(|t| t + 24);
    }
    h
}
