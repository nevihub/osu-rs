//! Walks every `reference/golden/*.judge.json`, replays the matching frames through [`run_replay`] and compares the
//! judgement list with what lazer's real player decided.
//!
//! Compared exactly: the number of judgements and, per position, `index`, `nested`, `result`, `max_result`, and the
//! final combo and max combo. `time` (an object's own time) is compared within 1e-6 ms, accuracy within 1e-9.
//!
//! `time_offset` is compared within 1e-6 ms where lazer's value is fixed by the replay frames. It is NOT fixed by
//! the frames for a result that lazer raises because time passed (a slider tail judged early by its leniency, a
//! circle missed by its window running out, spinner ticks): lazer's headless host clock decides on which pass
//! those happen, and two runs of the oracle on the same input give different offsets (see `CLOCK_DEPENDENT`).
//! For those the test checks that the offset is inside the range the rules allow, and says how many it did.
//!
//! `OSU_JUDGE_FILTER=<text>` runs only the files whose name contains the text. `OSU_JUDGE_DIR=<folder>` reads the
//! judge files from another folder (frames and maps are still read from the repository).

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use osu_core::{load_playable, Mods, PlayableBeatmap};
use osu_judge::golden::{parse_frames, parse_judge, JudgeFile};
use osu_judge::{run_replay_at, run_replay_phased, HitResult, Judgement, NestedKind};

const TIME_TOLERANCE: f64 = 1e-6;
const ACCURACY_TOLERANCE: f64 = 1e-9;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

/// The first line of a mismatch report plus counts.
struct Verdict {
    /// `None` when the file matches.
    first_mismatch: Option<String>,
    /// How many positions differ in a field that must match exactly.
    structural: usize,
    /// How many `time_offset`s differ where lazer's value is fixed by the replay frames.
    offset_strict: usize,
    /// How many `time_offset`s are clock-dependent and were only range-checked.
    offset_range_checked: usize,
    judgements: usize,
}

/// Whether a judgement's `time_offset` depends on lazer's host clock rather than on the replay frames.
///
/// Evidence (two runs of `lazer-oracle judge` on the same input, `linear` autoplay): only slider tails and spinner
/// ticks differ between runs. A circle or slider head that is hit takes the time of the press, which is a replay
/// frame time. A circle or head that is missed by running out of its window, and a slider tail or a spinner tick,
/// take the time of whichever pass of lazer's loop sees the condition first.
fn clock_dependent(lazer: &Judgement) -> bool {
    match lazer.nested {
        Some(NestedKind::Tail) | Some(NestedKind::SpinnerTick) => true,
        // A circle or head judged Miss by time passing; a click that misses is also `Miss` but is a frame time.
        // Both are only range-checked: the range is tight enough to tell them from a wrong result.
        None | Some(NestedKind::Head) => lazer.result == HitResult::Miss && lazer.max_result == HitResult::Great,
        Some(NestedKind::Tick) | Some(NestedKind::Repeat) => false,
    }
}

fn describe(j: &Judgement) -> String {
    format!(
        "object {} {} time {} offset {} {:?} (max {:?})",
        j.index,
        j.nested.map_or("-", |n| n.name()),
        j.time,
        j.time_offset,
        j.result,
        j.max_result
    )
}

fn compare(lazer: &JudgeFile, ours: &osu_judge::ReplayOutcome, strict_offsets: bool) -> Verdict {
    let mut v = Verdict { first_mismatch: None, structural: 0, offset_strict: 0, offset_range_checked: 0, judgements: lazer.judgements.len() };
    let first = |v: &mut Verdict, msg: String| {
        if v.first_mismatch.is_none() {
            v.first_mismatch = Some(msg);
        }
    };

    if lazer.judgements.len() != ours.judgements.len() {
        v.structural += 1;
        first(&mut v, format!("judgement count: lazer {}, ours {}", lazer.judgements.len(), ours.judgements.len()));
    }

    for (pos, (l, o)) in lazer.judgements.iter().zip(&ours.judgements).enumerate() {
        let same_identity = l.index == o.index && l.nested == o.nested && l.result == o.result && l.max_result == o.max_result && (l.time - o.time).abs() <= TIME_TOLERANCE;

        if !same_identity {
            v.structural += 1;
            first(&mut v, format!("position {pos}: lazer {}; ours {}", describe(l), describe(o)));
            continue;
        }

        let diff = (l.time_offset - o.time_offset).abs();

        if clock_dependent(l) && !strict_offsets {
            v.offset_range_checked += 1;

            // Tail: judged on the first pass at or after `end - 36`, before `end`. Anything else that depends on the clock
            // is late by at most the gap between two passes, and is never early.
            let ok = match l.nested {
                Some(NestedKind::Tail) => (-36.0..=0.0).contains(&o.time_offset),
                Some(NestedKind::SpinnerTick) => o.time_offset.is_finite() && (l.time_offset - o.time_offset).abs() < 400.0,
                _ => o.time_offset >= l.time_offset - 1e-6 - 40.0 && o.time_offset <= l.time_offset + 40.0,
            };

            if !ok {
                v.structural += 1;
                first(&mut v, format!("position {pos}: time offset out of range: lazer {}; ours {}", describe(l), describe(o)));
            }
        } else if diff > TIME_TOLERANCE {
            v.offset_strict += 1;
            first(&mut v, format!("position {pos}: time offset differs by {diff}: lazer {}; ours {}", describe(l), describe(o)));
        }
    }

    if lazer.combo != ours.score.combo {
        v.structural += 1;
        first(&mut v, format!("final combo: lazer {}, ours {}", lazer.combo, ours.score.combo));
    }

    if lazer.max_combo != ours.score.max_combo {
        v.structural += 1;
        first(&mut v, format!("final max combo: lazer {}, ours {}", lazer.max_combo, ours.score.max_combo));
    }

    if (lazer.accuracy - ours.score.accuracy()).abs() > ACCURACY_TOLERANCE {
        v.structural += 1;
        first(&mut v, format!("final accuracy: lazer {}, ours {}", lazer.accuracy, ours.score.accuracy()));
    }

    v
}

struct Case {
    name: String,
    map: String,
    mods: String,
    profile: String,
    judge_path: PathBuf,
}

fn find_cases(dir: &Path) -> Vec<Case> {
    let mut cases = Vec::new();

    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        let file = path.file_name().unwrap().to_string_lossy().to_string();

        let Some(stem) = file.strip_suffix(".judge.json") else { continue };
        // <map>.<mods>.<profile>
        let mut parts = stem.rsplitn(3, '.');
        let profile = parts.next().unwrap().to_string();
        let mods = parts.next().unwrap_or("NM").to_string();
        let map = parts.next().unwrap_or("").to_string();

        cases.push(Case { name: file.clone(), map, mods, profile, judge_path: path });
    }

    cases.sort_by(|a, b| a.name.cmp(&b.name));
    cases
}

fn run_case(root: &Path, case: &Case, strict_offsets: bool) -> Result<(Verdict, Vec<String>), String> {
    let golden = root.join("reference/golden");
    let map_path = root.join("reference/maps").join(format!("{}.osu", case.map));
    let map_bytes = std::fs::read(&map_path).map_err(|e| format!("cannot read {}: {e}", map_path.display()))?;

    let frames_path = if case.profile == "auto" {
        golden.join(format!("{}.{}.autoplay.json", case.map, case.mods))
    } else {
        golden.join(format!("{}.{}.{}.frames.json", case.map, case.mods, case.profile))
    };

    let read_json = |p: &Path| -> Result<serde_json::Value, String> {
        let text = std::fs::read_to_string(p).map_err(|e| format!("cannot read {}: {e}", p.display()))?;
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", p.display()))
    };

    let judge = parse_judge(&read_json(&case.judge_path)?).map_err(|e| format!("{}: {e}", case.judge_path.display()))?;
    let frames = parse_frames(&read_json(&frames_path)?).map_err(|e| format!("{}: {e}", frames_path.display()))?;

    let mods = Mods::from_codes(&judge.mods).map_err(|e| format!("mods {:?}: {e:?}", judge.mods))?;
    let map: Arc<PlayableBeatmap> = Arc::new(load_playable(&map_bytes, &mods).map_err(|e| format!("{}: {e:?}", map_path.display()))?);

    let phase = std::env::var("OSU_JUDGE_PHASE").ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
    // When the judge file records lazer's pass times they drive the replay; otherwise the pass times are modelled.
    let ours = match &judge.passes {
        Some(passes) => run_replay_at(map, &frames.frames, passes),
        None => run_replay_phased(map, &frames.frames, phase, &mut |_, _| {}),
    };
    let verdict = compare(&judge, &ours, strict_offsets);

    let mut context = Vec::new();

    if let Some(msg) = &verdict.first_mismatch {
        // Show a few judgements around the first differing position, for a quick look.
        if let Some(pos) = msg.strip_prefix("position ").and_then(|r| r.split(':').next()).and_then(|n| n.parse::<usize>().ok()) {
            for p in pos.saturating_sub(3)..(pos + 4).min(judge.judgements.len().max(ours.judgements.len())) {
                let mut line = format!("    [{p}] ");
                match judge.judgements.get(p) {
                    Some(j) => write!(line, "lazer {}", describe(j)).unwrap(),
                    None => write!(line, "lazer -").unwrap(),
                }
                match ours.judgements.get(p) {
                    Some(j) => write!(line, " | ours {}", describe(j)).unwrap(),
                    None => write!(line, " | ours -").unwrap(),
                }
                context.push(line);
            }
        }
    }

    Ok((verdict, context))
}

#[test]
fn every_judge_file_matches_lazer() {
    let root = repo_root();
    let dir = std::env::var("OSU_JUDGE_DIR").map(PathBuf::from).unwrap_or_else(|_| root.join("reference/golden"));
    let filter = std::env::var("OSU_JUDGE_FILTER").unwrap_or_default();
    let strict_offsets = std::env::var("OSU_JUDGE_STRICT_OFFSETS").is_ok();

    let cases: Vec<Case> = find_cases(&dir).into_iter().filter(|c| c.name.contains(&filter)).collect();

    assert!(
        !cases.is_empty(),
        "no *.judge.json files in {} (filter {:?}); generate them with `lazer-oracle judge` first",
        dir.display(),
        filter
    );

    let mut failed = Vec::new();
    let mut report = String::new();

    for case in &cases {
        match run_case(&root, case, strict_offsets) {
            Ok((v, context)) => match &v.first_mismatch {
                None => {
                    writeln!(
                        report,
                        "PASS {} ({} judgements; {} offsets range-checked as clock-dependent)",
                        case.name, v.judgements, v.offset_range_checked
                    )
                    .unwrap();
                }
                Some(msg) => {
                    writeln!(
                        report,
                        "FAIL {}: first mismatch: {msg}\n    ({} judgements; {} structural, {} strict offset mismatches)",
                        case.name, v.judgements, v.structural, v.offset_strict
                    )
                    .unwrap();
                    for line in context {
                        writeln!(report, "{line}").unwrap();
                    }
                    failed.push(case.name.clone());
                }
            },
            Err(e) => {
                writeln!(report, "FAIL {}: {e}", case.name).unwrap();
                failed.push(case.name.clone());
            }
        }
    }

    println!("{report}");
    println!("{} of {} judge files match", cases.len() - failed.len(), cases.len());

    assert!(failed.is_empty(), "{} judge files do not match lazer: {}", failed.len(), failed.join(", "));
}
