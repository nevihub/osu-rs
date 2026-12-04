//! Walks every `reference/golden/*.judge.json`.
//!
//! `every_judge_file_matches_lazer` replays the matching frames with an update pass at each of the recorded `passes`
//! and compares the judgement list with what lazer's real player decided. Compared exactly: the number of
//! judgements and, per position, `index`, `nested`, `result`, `max_result`, and the final combo and max combo.
//! `time` and `time_offset` are compared within 1e-6 ms, accuracy within 1e-9.
//!
//! `generated_passes_equal_recorded_passes` lets the crate produce the pass list itself (16 ms host steps with the
//! gameplay clock's drift recovery, plus replay frame times) and compares it with the recorded one.
//!
//! `OSU_JUDGE_FILTER=<text>` runs only the files whose name contains the text.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use osu_core::{load_playable, Mods, PlayableBeatmap};
use osu_judge::golden::{parse_frames, parse_judge, JudgeFile};
use osu_judge::Judgement;
use osu_judge::{run_replay, run_replay_at};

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
    /// How many `time_offset`s differ by more than the tolerance.
    offset_strict: usize,
    judgements: usize,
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

fn compare(lazer: &JudgeFile, ours: &osu_judge::ReplayOutcome) -> Verdict {
    let mut v = Verdict { first_mismatch: None, structural: 0, offset_strict: 0, judgements: lazer.judgements.len() };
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

        if diff > TIME_TOLERANCE {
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

/// Everything one case needs, loaded from the repository.
struct Loaded {
    judge: JudgeFile,
    frames: Vec<osu_judge::ReplayFrame>,
    map: Arc<PlayableBeatmap>,
    passes: Vec<f64>,
}

fn load_case(root: &Path, case: &Case) -> Result<Loaded, String> {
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
    let passes = judge.passes.clone().ok_or_else(|| format!("{} records no `passes`; regenerate it with the current oracle", case.name))?;

    let mods = Mods::from_codes(&judge.mods).map_err(|e| format!("mods {:?}: {e:?}", judge.mods))?;
    let map = Arc::new(load_playable(&map_bytes, &mods).map_err(|e| format!("{}: {e:?}", map_path.display()))?);

    Ok(Loaded { judge, frames: frames.frames, map, passes })
}

fn run_case(root: &Path, case: &Case) -> Result<(Verdict, Vec<String>), String> {
    let l = load_case(root, case)?;
    let ours = run_replay_at(Arc::clone(&l.map), &l.frames, &l.passes);
    let mut verdict = compare(&l.judge, &ours);

    // The replay handler must stop on the recorded times itself: a recorded pass it moves would be a pass lazer
    // did not run there.
    if let Some(pos) = l.passes.iter().zip(&ours.passes).position(|(a, b)| (a - b).abs() > TIME_TOLERANCE) {
        verdict.structural += 1;
        verdict.first_mismatch.get_or_insert(format!("recorded pass {pos} at {} is {} for the replay handler", l.passes[pos], ours.passes[pos]));
    }

    let judge = &l.judge;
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

fn cases() -> (PathBuf, Vec<Case>) {
    let root = repo_root();
    let dir = std::env::var("OSU_JUDGE_DIR").map(PathBuf::from).unwrap_or_else(|_| root.join("reference/golden"));
    let filter = std::env::var("OSU_JUDGE_FILTER").unwrap_or_default();

    let cases: Vec<Case> = find_cases(&dir).into_iter().filter(|c| c.name.contains(&filter)).collect();

    assert!(
        !cases.is_empty(),
        "no *.judge.json files in {} (filter {:?}); generate them with `lazer-oracle judge` first",
        dir.display(),
        filter
    );

    (root, cases)
}

#[test]
fn every_judge_file_matches_lazer() {
    let (root, cases) = cases();
    let mut failed = Vec::new();
    let mut report = String::new();

    for case in &cases {
        match run_case(&root, case) {
            Ok((v, context)) => match &v.first_mismatch {
                None => {
                    writeln!(report, "PASS {} ({} judgements, every time offset within {TIME_TOLERANCE} ms)", case.name, v.judgements).unwrap();
                }
                Some(msg) => {
                    writeln!(
                        report,
                        "FAIL {}: first mismatch: {msg}\n    ({} judgements; {} structural, {} offset mismatches)",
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

/// The crate's own pass generator (16 ms host steps, drift recovery of the gameplay clock, replay frame times)
/// must give exactly the pass list lazer recorded.
#[test]
fn generated_passes_equal_recorded_passes() {
    let (root, cases) = cases();
    let mut failed = Vec::new();

    for case in &cases {
        let l = match load_case(&root, case) {
            Ok(l) => l,
            Err(e) => {
                println!("FAIL {}: {e}", case.name);
                failed.push(case.name.clone());
                continue;
            }
        };

        let ours = run_replay(Arc::clone(&l.map), &l.frames);
        let n = l.passes.len().min(ours.passes.len());
        let worst = (0..n).map(|i| (l.passes[i] - ours.passes[i]).abs()).fold(0.0, f64::max);

        let first_bad = (0..n).find(|&i| (l.passes[i] - ours.passes[i]).abs() > TIME_TOLERANCE);

        if l.passes.len() == ours.passes.len() && first_bad.is_none() {
            println!("PASS {}: {} passes equal, largest difference {worst:e} ms", case.name, n);
        } else {
            let at = first_bad.unwrap_or(n);
            println!(
                "FAIL {}: recorded {} passes, generated {}; first difference at pass {at}: recorded {:?}, generated {:?}",
                case.name,
                l.passes.len(),
                ours.passes.len(),
                l.passes.get(at),
                ours.passes.get(at)
            );
            failed.push(case.name.clone());
        }

        // The generated play must also judge like lazer.
        let verdict = compare(&l.judge, &ours);
        if let Some(m) = verdict.first_mismatch {
            println!("FAIL {}: generated play differs from lazer: {m}", case.name);
            failed.push(case.name.clone());
        }
    }

    println!("{} of {} cases generate lazer's passes and judgements", cases.len() - failed.len(), cases.len());
    assert!(failed.is_empty(), "{} files: {}", failed.len(), failed.join(", "));
}
