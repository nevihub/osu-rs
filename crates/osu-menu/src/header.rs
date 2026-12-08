//! The few numbers the menu reads from a `.osu` file: the `[Difficulty]` values and the object counts. It does not
//! build the map; `osu-core` does that at play time.

/// Difficulty settings and object counts of one `.osu` file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Header {
    pub ar: f32,
    pub cs: f32,
    pub od: f32,
    pub hp: f32,
    /// Counts of hit objects by kind. All 0 when parsed with `counts = false`.
    pub circles: u32,
    pub sliders: u32,
    pub spinners: u32,
    /// Time of the first hit object (ms); 0 when the file has none. Stable's "Length:" counts from 0 to the last object, so the
    /// song select adds it to lazer's playable length (last end minus first start).
    pub first_ms: f64,
}

/// Reads `bytes`. With `counts` false it stops after `[Difficulty]`, which saves most of the work.
/// A missing `ApproachRate` equals `OverallDifficulty`, as in osu! file format v7 and older (STRONG: lazer's decoder
/// `LegacyBeatmapDecoder` does `ApproachRate = OverallDifficulty` before it reads the line). Missing values are 5.
pub fn parse_header(bytes: &[u8], counts: bool) -> Header {
    let mut h = Header { ar: f32::NAN, cs: 5.0, od: 5.0, hp: 5.0, circles: 0, sliders: 0, spinners: 0, first_ms: 0.0 };
    #[derive(PartialEq)]
    enum Sec {
        Other,
        Difficulty,
        Objects,
    }
    let mut sec = Sec::Other;
    for raw in bytes.split(|b| *b == b'\n') {
        let line = raw.strip_suffix(b"\r").unwrap_or(raw);
        if line.first() == Some(&b'[') {
            if sec == Sec::Difficulty && !counts {
                break;
            }
            sec = match line {
                l if l.starts_with(b"[Difficulty]") => Sec::Difficulty,
                l if l.starts_with(b"[HitObjects]") => Sec::Objects,
                _ => Sec::Other,
            };
            continue;
        }
        match sec {
            Sec::Difficulty => {
                let Some(colon) = line.iter().position(|b| *b == b':') else { continue };
                let key = String::from_utf8_lossy(&line[..colon]);
                let val = String::from_utf8_lossy(&line[colon + 1..]);
                let Ok(v) = val.trim().parse::<f32>() else { continue };
                match key.trim() {
                    "HPDrainRate" => h.hp = v,
                    "CircleSize" => h.cs = v,
                    "OverallDifficulty" => {
                        h.od = v;
                    }
                    "ApproachRate" => h.ar = v,
                    _ => {}
                }
            }
            Sec::Objects if counts => {
                // x,y,time,type,...
                let mut f = line.split(|b| *b == b',');
                if h.circles + h.sliders + h.spinners == 0 {
                    h.first_ms = line.split(|b| *b == b',').nth(2).and_then(|t| std::str::from_utf8(t).ok()).and_then(|t| t.trim().parse::<f64>().ok()).unwrap_or(0.0);
                }
                let ty = f.nth(3).and_then(|t| std::str::from_utf8(t).ok()).and_then(|t| t.trim().parse::<u32>().ok());
                match ty {
                    Some(t) if t & 1 != 0 => h.circles += 1,
                    Some(t) if t & 2 != 0 => h.sliders += 1,
                    Some(t) if t & 8 != 0 => h.spinners += 1,
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if h.ar.is_nan() {
        h.ar = h.od;
    }
    // lazer: LegacyBeatmapDecoder clamps all four to 0..10.
    h.ar = h.ar.clamp(0.0, 10.0);
    h.cs = h.cs.clamp(0.0, 10.0);
    h.od = h.od.clamp(0.0, 10.0);
    h.hp = h.hp.clamp(0.0, 10.0);
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "osu file format v14\r\n\r\n[Difficulty]\r\nHPDrainRate:6\r\nCircleSize:4.2\r\nOverallDifficulty:8.5\r\nApproachRate:9.3\r\nSliderMultiplier:1.4\r\n\r\n[TimingPoints]\r\n0,500,4,2,0,60,1,0\r\n\r\n[HitObjects]\r\n256,192,1000,1,0\r\n100,100,2000,2,0,L|200:100,1,100\r\n256,192,3000,12,0,5000\r\n256,192,4000,5,0\r\n";

    #[test]
    fn reads_difficulty_and_counts() {
        let h = parse_header(MAP.as_bytes(), true);
        assert_eq!((h.hp, h.cs, h.od, h.ar), (6.0, 4.2, 8.5, 9.3));
        assert_eq!((h.circles, h.sliders, h.spinners), (2, 1, 1));
        assert_eq!(h.first_ms, 1000.0);
    }

    #[test]
    fn header_only_stops_early() {
        let h = parse_header(MAP.as_bytes(), false);
        assert_eq!(h.ar, 9.3);
        assert_eq!((h.circles, h.sliders, h.spinners), (0, 0, 0));
    }

    #[test]
    fn missing_ar_takes_od() {
        let h = parse_header(b"[Difficulty]\nOverallDifficulty:7\n", false);
        assert_eq!((h.ar, h.od), (7.0, 7.0));
    }
}
