//! Local replay analysis. Rejudge only the recorded frames, then compare the same chart intervals.
//! Practice windows are an osu-rs heuristic. Start at an object, include up to 15 seconds and
//! require 12 basic judgements. Rank accuracy loss plus miss rate (combo cost), with small timing
//! penalties and less weight on short samples. Offer at most three nonoverlapping sections.

use crate::section_acc::SectionAcc;
use osu_judge::{Judgement, JudgementScore};
use std::fmt::Write;
use std::path::Path;
use std::sync::Arc;

/// The slowest and fastest play speed the report rejudges (the menu's speed, `--rate`, DT and HT
/// all stay inside; the app's `args` re-exports these, so there is one pair of bounds).
pub const MIN_RATE: f64 = 0.25;
pub const MAX_RATE: f64 = 3.0;

const MIN_BASIC: u32 = 12;
const MIN_TIMED: u32 = 6;

/// One cumulative sample at every object time. A loop includes every result at A and none at B,
/// even if multiple objects have exactly the same timestamp.
struct Timeline {
    samples: Vec<(f64, SectionAcc)>,
    starts: Vec<f64>,
    end: f64,
}

impl Timeline {
    fn new(map: &osu_core::PlayableBeatmap, mut results: Vec<Judgement>, end: f64) -> Self {
        results.sort_unstable_by(|x, y| x.time.total_cmp(&y.time));
        let mut starts = Vec::new();
        let mut totals = SectionAcc::default();
        let mut samples = Vec::with_capacity(results.len());
        for j in results {
            if j.result.is_basic() && starts.last() != Some(&j.time.floor()) {
                starts.push(j.time.floor());
            }
            totals.record(&j);
            // lazer: HitEventExtensions.CalculateUnstableRate excludes ticks, repeats and misses.
            if j.result.is_hit() && j.has_hit_windows(map) {
                totals.timing(j.time_offset / j.gameplay_rate);
            }
            samples.push((j.time, totals));
        }
        Self { samples, starts, end }
    }

    fn before(&self, t: f64) -> SectionAcc {
        let i = self.samples.partition_point(|(time, _)| *time < t);
        self.samples[..i].last().map_or_else(SectionAcc::default, |p| p.1)
    }

    fn section(&self, a: f64, b: f64) -> SectionAcc {
        self.before(b).since(self.before(a))
    }

    fn weakest(&self) -> Vec<(f64, f64)> {
        let mut candidates = Vec::new();
        for &a in &self.starts {
            let b = (a + 15_000.0).min(self.end);
            if b <= a {
                continue;
            }
            let sample = self.section(a, b);
            if sample.basics < MIN_BASIC {
                continue;
            }
            let stats = sample.stats();
            let n = f64::from(sample.basics);
            let mut loss = 1.0 - stats.accuracy + f64::from(stats.misses) / n;
            if sample.err_count >= MIN_TIMED {
                loss += (stats.mean_error_ms.unwrap_or_default().abs() / 1000.0).min(0.05);
                loss += (stats.unstable_rate.unwrap_or_default() / 4000.0).min(0.05);
            }
            if loss > 1e-9 {
                candidates.push((loss * n / (n + 8.0), a, b));
            }
        }
        candidates.sort_by(|x, y| y.0.total_cmp(&x.0));
        let mut picked = Vec::new();
        for (_, a, b) in candidates {
            if picked.iter().all(|&(x, y)| b <= x || a >= y) {
                picked.push((a, b));
                if picked.len() == 3 {
                    break;
                }
            }
        }
        picked
    }
}

struct Attempt {
    name: String,
    title: String,
    mods: String,
    status: String,
    counts: JudgementScore,
    score: Option<i64>,
    timeline: Timeline,
}

/// Playback can drop mods for viewing. A comparison must be able to reproduce them.
fn checked_mods(osr: &osu_replay::Osr) -> Result<String, String> {
    if osr.info.as_ref().is_none_or(|i| i.mods.is_empty()) {
        let bits = osr.legacy_mods;
        for (bit, name) in [(2, "TD"), (11, "AT"), (22, "CN"), (29, "SV2")] {
            if bits & (1 << bit) != 0 {
                return Err(format!("unsupported replay mod {name}"));
            }
        }
        if bits != osu_replay::legacy_mod_bits(&osu_replay::legacy_mod_codes(bits)) {
            return Err("unsupported legacy mod combination".into());
        }
    }
    let codes = osr.mod_codes();
    for code in codes.split('+').filter(|c| !c.is_empty()) {
        let (key, params) = code.split_once(':').unwrap_or((code, ""));
        match key {
            "RD" if !params.split(';').any(|p| p.starts_with("Seed=")) => return Err("RD replay has no random seed".into()),
            "AL" | "BL" | "CL" | "DA" | "DC" | "DT" | "EZ" | "FL" | "HD" | "HR" | "HT" | "MR" | "NC" |
            "NF" | "NM" | "PF" | "RD" | "SD" | "SG" | "SO" | "ST" | "TC" | "TP" => {}
            _ => return Err(format!("unsupported replay mod {key}")),
        }
    }
    Ok(if codes.is_empty() { "NM".into() } else { codes })
}

fn analyze(replay: &Path, bytes: &[u8], md5: &str, hit_animations: bool) -> Result<Attempt, String> {
    let osr = crate::replay_setup::read(replay)?;
    if !osr.beatmap_md5.eq_ignore_ascii_case(md5) {
        return Err(format!("{} is for a different beatmap ({} vs {md5})", replay.display(), osr.beatmap_md5));
    }
    if osr.frames.is_empty() {
        return Err(format!("{} has no recorded frames", replay.display()));
    }
    let mods = checked_mods(&osr).map_err(|e| format!("{}: {e}", replay.display()))?;
    let setup = crate::replay_setup::setup_of(&osr)?;
    if !(MIN_RATE..=MAX_RATE).contains(&setup.mods.rate) {
        return Err(format!("unsupported playback rate {}", setup.mods.rate));
    }
    let map = Arc::new(osu_core::load_playable(bytes, &setup.mods).map_err(|e| format!("cannot load osu!standard beatmap: {e}"))?);
    if map.objects.is_empty() {
        return Err("beatmap has no hit objects".into());
    }
    let frames = osr.frames(osu_replay::early_version_offset(map.format_version));
    let mut run = osu_judge::run_recording_with_hit_animations(
        Arc::clone(&map), &frames, setup.extras.fail_conditions(), crate::replay_source::source_of(&osr), hit_animations,
    );
    let fail = run.would_fail.filter(|_| !setup.mods.no_fail);
    if let Some(f) = fail {
        run.judgements.truncate(f.judgement + 1);
    }
    let counts = run.judgements.last().map_or_else(JudgementScore::default, |j| j.score);
    let total = run.score.setup().max_basic_judgements;
    let judged = run.judgements.iter().filter(|j| j.result.is_basic()).count();
    let complete = run.finished && fail.is_none() && judged == total as usize;
    let (state, end) = if let Some(f) = fail {
        (format!("Failed at {:.0} ms", f.time), f.time.floor() + 1.0)
    } else if complete {
        ("Complete".to_owned(), map.objects.iter().map(|o| o.end_time).fold(0.0, f64::max).ceil() + 500.0)
    } else {
        let end = frames.last().unwrap().time;
        (format!("Incomplete at {end:.0} ms"), end.floor() + 1.0)
    };
    let file = replay.file_name().unwrap_or_default().to_string_lossy();
    Ok(Attempt {
        title: format!("{} [{}]", map.metadata.title, map.metadata.version),
        name: format!("{file} ({})", osr.username),
        mods: format!("{mods} at {:.2}x", setup.mods.rate),
        status: format!("{state} ({judged}/{total})"),
        counts,
        score: complete.then(|| run.score.total_score()),
        timeline: Timeline::new(&map, run.judgements, end),
    })
}

fn timing(sample: SectionAcc) -> String {
    let stats = sample.stats();
    let Some(mean) = stats.mean_error_ms else { return "No timed hits".into() };
    let mut text = format!("{mean:+.1} ms ({} hits)", sample.err_count);
    if sample.err_count > 1 {
        let _ = write!(text, "  UR {:.1}", stats.unstable_rate.unwrap());
    }
    text
}

impl Attempt {
    fn rows(&self) -> [(&'static str, String); 8] {
        let c = &self.counts;
        let all = self.timeline.before(f64::INFINITY);
        [
            ("Replay", self.name.clone()),
            ("Mods", self.mods.clone()),
            ("Status", self.status.clone()),
            ("Accuracy", if all.stats().judged == 0 { "—".into() } else { format!("{:.2}%", 100.0 * c.accuracy) }),
            ("Hits", format!("300 × {}   100 × {}   50 × {}   miss {}", c.great, c.ok, c.meh, c.miss)),
            ("Max combo", format!("{}x", c.max_combo)),
            ("Score", self.score.map_or_else(|| "—".into(), |s| s.to_string())),
            ("Mean error", timing(all)),
        ]
    }

    fn section_line(&self, a: f64, b: f64) -> String {
        if b > self.timeline.end && self.score.is_none() {
            return "Recording ends before this section finishes".into();
        }
        let sample = self.timeline.section(a, b);
        let s = sample.stats();
        let mut line = format!("miss {}/{}  acc {:.2}%", s.misses, sample.basics, s.accuracy * 100.0);
        if sample.err_count >= MIN_TIMED {
            let _ = write!(line, "  {}", timing(sample));
        }
        line
    }
}

/// Analyze local files without opening a window, audio device or beatmap library.
pub fn report(map: &Path, replay: &Path, compare: Option<&Path>) -> Result<String, String> {
    report_with_hit_animations(map, replay, compare, true)
}

/// Rejudge both recordings under the same Classic hit-animation setting.
pub fn report_with_hit_animations(map: &Path, replay: &Path, compare: Option<&Path>, hit_animations: bool) -> Result<String, String> {
    let bytes = std::fs::read(map).map_err(|e| format!("cannot read {}: {e}", map.display()))?;
    let md5 = osu_core::golden::md5_hex(&bytes);
    let first = analyze(replay, &bytes, &md5, hit_animations)?;
    let second = compare.map(|p| analyze(p, &bytes, &md5, hit_animations)).transpose()?;
    let mut out = format!("Practice report — {}\n", first.title);
    let rows = first.rows();
    let width = rows.iter().map(|(_, s)| s.chars().count()).max().unwrap();
    let right = second.as_ref().map(Attempt::rows);
    for (i, (key, value)) in rows.iter().enumerate() {
        if let Some(other) = &right {
            let _ = writeln!(out, "{key:<12} A  {value:width$}    B  {}", other[i].1);
        } else {
            let _ = writeln!(out, "{key:<12} {value}");
        }
    }
    if let Some(other) = &second {
        if first.mods != other.mods {
            out.push_str("The two plays used different mods or rates. Timing is in real milliseconds.\n");
        }
        if first.score.is_some() && other.score.is_some() {
            let (a, b) = (first.counts, other.counts);
            let _ = writeln!(out, "Change from A to B   accuracy {:+.2} percentage points   miss {:+}   max combo {:+}",
                100.0 * (b.accuracy - a.accuracy), i64::from(b.miss) - i64::from(a.miss), i64::from(b.max_combo) - i64::from(a.max_combo));
        }
    }
    if first.score.is_none() || second.as_ref().is_some_and(|b| b.score.is_none()) {
        out.push_str("Only recorded judgements count. The remaining notes are excluded.\n");
    }
    out.push_str("Positive timing is late. UR measures timing spread.\n");
    let mut shown = Vec::new();
    for (label, attempt) in [("A", Some(&first)), ("B", second.as_ref())] {
        let Some(attempt) = attempt else { continue };
        for (start, end) in attempt.timeline.weakest() {
            if shown.contains(&(start, end)) {
                continue;
            }
            shown.push((start, end));
            let _ = write!(out, "\n--loop {start:.0},{end:.0}   ");
            if let Some(other) = &second {
                let _ = write!(out, "Suggested for {label}\n    A  {}\n    B  {}", first.section_line(start, end), other.section_line(start, end));
            } else {
                out.push_str(&first.section_line(start, end));
            }
        }
    }
    if shown.is_empty() {
        out.push_str("\nNo weak sections with 12 or more judged objects in 15 seconds.");
    }
    Ok(out)
}
#[test]
fn a_window_includes_all_ties_at_a_and_none_at_b() {
    let mut sample = SectionAcc::default();
    let mut samples = Vec::new();
    for (t, error) in [(500.0, -80.0), (1000.0, 10.0), (1000.0, -10.0), (2000.0, 15.0), (2000.0, 30.0)] {
        sample.timing(error);
        samples.push((t, sample));
    }
    let t = Timeline { samples, starts: Vec::new(), end: 3000.0 };
    let s = t.section(1000.0, 2000.0);
    assert_eq!(s.err_count, 2);
    assert!(s.stats().mean_error_ms.unwrap().abs() < 1e-9);
    assert!((s.stats().unstable_rate.unwrap() - 100.0).abs() < 1e-9);
    assert_eq!(t.section(1001.0, 2000.0).stats().mean_error_ms, None);
}
