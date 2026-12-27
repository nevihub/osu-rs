//! Walks every `reference/golden/*.judge.json`.
//!
//! `every_judge_file_matches_lazer` replays the matching frames with an update pass at each of the recorded `passes`
//! and compares the judgement list with what lazer's real player decided. Compared exactly: the number of
//! judgements and, per position, `index`, `nested`, `result`, `max_result`, and the final combo and max combo.
//! `time` and `time_offset` are compared within 1e-6 ms, accuracy within 1e-9.
//!
//! Score and health are compared too, for every judgement and every pass: `total_score`, `combo` and the final total
//! score exactly; `health`, `health_before`, `health_change` and the health after every pass within 1e-9
//! (the largest difference is printed); the setups of both processors (score multiplier and maxima, drain rate,
//! target health, break and no-drain periods); and the moment health first reached the fail condition. Each
//! judgement's `nested_index` must point at the nested object it names.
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
use osu_judge::{run_replay_at_conditions, run_replay_conditions, FailConditions};

const TIME_TOLERANCE: f64 = 1e-6;
const ACCURACY_TOLERANCE: f64 = 1e-9;
const HEALTH_TOLERANCE: f64 = 1e-9;

fn repo_root() -> PathBuf {
    crate::manifest_dir().join("../..").canonicalize().expect("repo root")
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
    /// Largest absolute difference of any health value (per judgement, per pass, final) and of the drain rate.
    health_max_diff: f64,
    /// How many score / health / setup fields differ.
    score_health: usize,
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

fn compare(lazer: &JudgeFile, ours: &osu_judge::ReplayOutcome, map: &PlayableBeatmap) -> Verdict {
    let mut v = Verdict { first_mismatch: None, structural: 0, offset_strict: 0, judgements: lazer.judgements.len(), health_max_diff: 0.0, score_health: 0 };
    let first = |v: &mut Verdict, msg: String| {
        if v.first_mismatch.is_none() {
            v.first_mismatch = Some(msg);
        }
    };

    // the count is reported after the first position that differs: that one says where the two plays part
    let count_differs = lazer.judgements.len() != ours.judgements.len();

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

    if count_differs {
        v.structural += 1;
        first(&mut v, format!("judgement count: lazer {}, ours {}", lazer.judgements.len(), ours.judgements.len()));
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

    compare_score_health(lazer, ours, &mut v);

    for (pos, o) in ours.judgements.iter().enumerate() {
        if let Some(msg) = nested_index_problem(map, o) {
            v.structural += 1;
            first(&mut v, format!("position {pos}: {msg}"));
        }
    }

    v
}

/// `nested_index` must be `None` for an object itself and otherwise point at the nested object the judgement names.
fn nested_index_problem(map: &PlayableBeatmap, j: &Judgement) -> Option<String> {
    use osu_core::HitObjectKind;
    use osu_judge::NestedKind;

    let (Some(kind), Some(k)) = (j.nested, j.nested_index) else {
        return (j.nested.is_some() != j.nested_index.is_some()).then(|| format!("nested {:?} but nested_index {:?}", j.nested, j.nested_index));
    };

    match (&map.objects[j.index].kind, kind) {
        (HitObjectKind::Slider(s), NestedKind::Head | NestedKind::Tick | NestedKind::Repeat | NestedKind::Tail) => {
            let Some(n) = s.nested.get(k) else { return Some(format!("nested_index {k} is out of range ({} nested objects)", s.nested.len())) };
            let same_kind = NestedKind::from(n.kind) == kind;
            (!same_kind || n.start_time != j.time).then(|| format!("nested_index {k} is a {:?} at {}, the judgement is a {} at {}", n.kind, n.start_time, kind.name(), j.time))
        }
        (HitObjectKind::Spinner(s), NestedKind::SpinnerTick) => {
            let Some(t) = s.ticks.get(k) else { return Some(format!("nested_index {k} is out of range ({} ticks)", s.ticks.len())) };
            (t.start_time != j.time).then(|| format!("nested_index {k} is a spinner tick at {}, the judgement is at {}", t.start_time, j.time))
        }
        _ => Some(format!("nested kind {} on a different kind of object", kind.name())),
    }
}

/// total score, combo, health, the setups and the fail moment.
fn compare_score_health(lazer: &JudgeFile, ours: &osu_judge::ReplayOutcome, v: &mut Verdict) {
    let bad = |v: &mut Verdict, msg: String| {
        v.score_health += 1;
        if v.first_mismatch.is_none() {
            v.first_mismatch = Some(msg);
        }
    };

    if lazer.total_score != ours.score.total_score() {
        bad(v, format!("final total score: lazer {}, ours {}", lazer.total_score, ours.score.total_score()));
    }

    // lazer: GetDisplayScore(Classic), from the setup's basic judgement count
    if lazer.classic_score != ours.score.classic_score() {
        bad(v, format!("final classic score: lazer {}, ours {}", lazer.classic_score, ours.score.classic_score()));
    }

    let Some(sh) = &lazer.score_health else {
        bad(v, "the judge file has no score and health fields; regenerate it with the current oracle".to_string());
        return;
    };

    let health_diff = |v: &mut Verdict, a: f64, b: f64| -> bool {
        let d = (a - b).abs();
        v.health_max_diff = v.health_max_diff.max(d);
        d <= HEALTH_TOLERANCE
    };

    // per judgement
    for (pos, ((l, rec), o)) in lazer.judgements.iter().zip(&sh.records).zip(&ours.judgements).enumerate() {
        if rec.total_score != o.total_score {
            bad(v, format!("position {pos}: total score after {}: lazer {}, ours {}", describe(l), rec.total_score, o.total_score));
        }
        let classic = osu_judge::classic_score(o.total_score, ours.score.setup().max_basic_judgements);
        if rec.classic_score != classic {
            bad(v, format!("position {pos}: classic score after {}: lazer {}, ours {}", describe(l), rec.classic_score, classic));
        }
        if rec.combo != o.combo {
            bad(v, format!("position {pos}: combo after {}: lazer {}, ours {}", describe(l), rec.combo, o.combo));
        }
        for (name, a, b) in [("health before", rec.health_before, o.health_before), ("health change", rec.health_change, o.health_change), ("health after", rec.health, o.health)] {
            if !health_diff(v, a, b) {
                bad(v, format!("position {pos}: {name} of {}: lazer {a}, ours {b}", describe(l)));
            }
        }
    }

    // lazer's own numbers must agree with each other: a pass that raised judgements ends with the health of the last of them
    for (pos, rec) in sh.records.iter().enumerate() {
        let last_of_pass = sh.records.get(pos + 1).is_none_or(|next| next.pass != rec.pass);

        if last_of_pass && sh.pass_health.get(rec.pass) != Some(&rec.health) {
            bad(v, format!("the oracle's own data: pass {} ends with health {:?} but its last judgement (position {pos}) left {}", rec.pass, sh.pass_health.get(rec.pass), rec.health));
        }
    }

    // per pass
    if sh.pass_health.len() != ours.pass_health.len() {
        bad(v, format!("pass health count: lazer {}, ours {}", sh.pass_health.len(), ours.pass_health.len()));
    }
    for (k, (a, b)) in sh.pass_health.iter().zip(&ours.pass_health).enumerate() {
        if !health_diff(v, *a, *b) {
            bad(v, format!("pass {k} (time {:?}): health lazer {a}, ours {b}", lazer.passes.as_ref().and_then(|p| p.get(k))));
        }
    }

    // setups
    let (ls, os) = (&sh.score_setup, ours.score.setup());
    let setup = |v: &mut Verdict, name: &str, ok: bool, a: String, b: String| {
        if !ok {
            bad(v, format!("score/health setup `{name}`: lazer {a}, ours {b}"));
        }
    };
    setup(v, "multiplier", ls.multiplier == os.multiplier, ls.multiplier.to_string(), os.multiplier.to_string());
    setup(v, "maximum_base_score", ls.maximum_base_score == os.maximum_base_score, ls.maximum_base_score.to_string(), os.maximum_base_score.to_string());
    setup(
        v,
        "maximum_accuracy_judgement_count",
        ls.maximum_accuracy_judgement_count == os.maximum_accuracy_judgement_count,
        ls.maximum_accuracy_judgement_count.to_string(),
        os.maximum_accuracy_judgement_count.to_string(),
    );
    setup(v, "maximum_combo_portion", ls.maximum_combo_portion == os.maximum_combo_portion, ls.maximum_combo_portion.to_string(), os.maximum_combo_portion.to_string());
    setup(v, "maximum_total_score", ls.maximum_total_score == os.maximum_total_score, ls.maximum_total_score.to_string(), os.maximum_total_score.to_string());
    setup(v, "max_basic_judgements", ls.max_basic_judgements == os.max_basic_judgements, ls.max_basic_judgements.to_string(), os.max_basic_judgements.to_string());
    setup(v, "maximum_combo", ls.maximum_combo == os.maximum_combo, ls.maximum_combo.to_string(), os.maximum_combo.to_string());
    // lazer's `MaximumStatistics` by kind: the file lists the judgements of the play, so the counts of their max results are lazer's own
    // numbers when it was judged to the end (a play cut short by a fail lists fewer)
    if ls.maximum_statistics.iter().sum::<u32>() == os.maximum_statistics.iter().sum::<u32>() {
        setup(v, "maximum_statistics", ls.maximum_statistics == os.maximum_statistics, format!("{:?}", ls.maximum_statistics), format!("{:?}", os.maximum_statistics));
    }

    let (lh, oh) = (&sh.health_setup, &ours.health_setup);
    v.health_max_diff = v.health_max_diff.max((lh.drain_rate - oh.drain_rate).abs());
    setup(v, "drain_rate", lh.drain_rate == oh.drain_rate, format!("{:?}", lh.drain_rate), format!("{:?}", oh.drain_rate));
    setup(v, "drain_start_time", lh.drain_start_time == oh.drain_start_time, lh.drain_start_time.to_string(), oh.drain_start_time.to_string());
    setup(v, "drain_lenience", lh.drain_lenience == oh.drain_lenience, lh.drain_lenience.to_string(), oh.drain_lenience.to_string());
    setup(v, "hp", lh.hp == oh.hp, lh.hp.to_string(), oh.hp.to_string());
    setup(v, "target_minimum_health", lh.target_minimum_health == oh.target_minimum_health, lh.target_minimum_health.to_string(), oh.target_minimum_health.to_string());
    setup(v, "gameplay_end_time", lh.gameplay_end_time == oh.gameplay_end_time, lh.gameplay_end_time.to_string(), oh.gameplay_end_time.to_string());
    setup(v, "increase_count", lh.increase_count == oh.increase_count, lh.increase_count.to_string(), oh.increase_count.to_string());
    setup(v, "increase_sum", lh.increase_sum == oh.increase_sum, format!("{:?}", lh.increase_sum), format!("{:?}", oh.increase_sum));
    setup(v, "first_increase_time", lh.first_increase_time == oh.first_increase_time, lh.first_increase_time.to_string(), oh.first_increase_time.to_string());
    setup(v, "last_increase_time", lh.last_increase_time == oh.last_increase_time, lh.last_increase_time.to_string(), oh.last_increase_time.to_string());
    setup(v, "breaks", lh.breaks == oh.breaks, format!("{:?}", lh.breaks), format!("{:?}", oh.breaks));
    setup(v, "no_drain_periods", lh.no_drain_periods == oh.no_drain_periods, format!("{:?}", lh.no_drain_periods), format!("{:?}", oh.no_drain_periods));
    setup(v, "hp_multiplier_normal", lh.hp_multiplier_normal == oh.hp_multiplier_normal, format!("{:?}", lh.hp_multiplier_normal), format!("{:?}", oh.hp_multiplier_normal));

    // the fail moment
    let same_fail = match (sh.would_fail, ours.would_fail) {
        (None, None) => true,
        (Some(a), Some(b)) => a.judgement == b.judgement && (a.time - b.time).abs() <= TIME_TOLERANCE,
        _ => false,
    };
    setup(v, "would_fail", same_fail, format!("{:?}", sh.would_fail), format!("{:?}", ours.would_fail));
}

struct Case {
    name: String,
    map: String,
    mods: String,
    profile: String,
    judge_path: PathBuf,
    /// The folder that holds this case's frames and autoplay files (the judge file's own folder).
    dir: PathBuf,
}

fn find_cases(dir: &Path) -> Vec<Case> {
    let mut cases = Vec::new();
    collect_cases(dir, &mut cases);
    // The mod proofs (Perfect, Sudden Death, No Fail, rate mods) live in a folder of their own, in the same file format.
    let proofs = dir.join("mods-proof");
    if proofs.is_dir() {
        collect_cases(&proofs, &mut cases);
    }
    cases.sort_by(|a, b| a.name.cmp(&b.name));
    cases
}

fn collect_cases(dir: &Path, cases: &mut Vec<Case>) {
    for entry in std::fs::read_dir(dir).unwrap_or_else(|e| panic!("cannot read {}: {e}", dir.display())) {
        let path = entry.unwrap().path();
        let file = path.file_name().unwrap().to_string_lossy().to_string();

        let Some(stem) = file.strip_suffix(".judge.json") else { continue };
        // <map>.<mods>.<profile>: the mods tag may itself contain dots (a rate setting such as
        // `DT_SpeedChange=1.25`), so the profile is the last segment and the map the first.
        let Some((before_profile, profile)) = stem.rsplit_once('.') else { continue };
        let (map, mods) = match before_profile.split_once('.') {
            Some((m, mo)) => (m.to_string(), mo.to_string()),
            None => (before_profile.to_string(), "NM".to_string()),
        };
        let profile = profile.to_string();

        cases.push(Case { name: file.clone(), map, mods, profile, judge_path: path, dir: dir.to_path_buf() });
    }
}

/// Everything one case needs, loaded from the repository.
struct Loaded {
    input_passes: Option<Vec<serde_json::Value>>,
    judge: JudgeFile,
    frames: Vec<osu_judge::ReplayFrame>,
    /// The frames of lazer's auto player for the same map and mods, which Autopilot follows.
    autopilot: Option<Vec<osu_judge::ReplayFrame>>,
    map: Arc<PlayableBeatmap>,
    passes: Vec<f64>,
    step_ms: f64,
    /// The fail conditions of Sudden Death or Perfect in the file's mods.
    conditions: FailConditions,
}

/// The mods of a judge file as the game plays them: Nightcore and Daycore are the rate of Double Time and Half Time here (their beat sounds
/// have their own test), No Fail changes no judgement (only the score multiplier, which `Mods` carries), and Sudden Death (with `FailOnSliderTail`) and Perfect are fail conditions of the
/// judge, not map mods (the same split as `osu-app`'s `ModExtras::split_codes`).
fn split_play_mods(codes: &str) -> (String, FailConditions) {
    let mut core = Vec::new();
    let mut c = FailConditions::default();
    for code in codes.split(|ch: char| ch == '+' || ch == ',' || ch.is_whitespace()).filter(|x| !x.is_empty()) {
        let (acronym, settings) = code.split_once(':').unwrap_or((code, ""));
        match acronym {
            // Nightcore/Daycore are Double/Half Time here, settings (SpeedChange) kept.
            "NC" => core.push(if settings.is_empty() { "DT".to_string() } else { format!("DT:{settings}") }),
            "DC" => core.push(if settings.is_empty() { "HT".to_string() } else { format!("HT:{settings}") }),
            // Cinema is Autoplay with the playfield hidden: the judgements are the auto player's
            "CN" => {}
            "PF" => c.perfect = true,
            "SD" => {
                c.sudden_death = true;
                c.slider_tail = settings.split(';').any(|kv| kv.eq_ignore_ascii_case("FailOnSliderTail=true"));
            }
            _ => core.push(code.to_string()),
        }
    }
    (core.join("+"), c)
}

fn load_case(root: &Path, case: &Case) -> Result<Loaded, String> {
    let golden = case.dir.clone();
    // Generated cases keep their private chart beside their frames, outside reference/.
    let map_dir = std::env::var_os("OSU_DIFF_MAPS").map(PathBuf::from).unwrap_or_else(|| root.join("reference/maps"));
    let map_path = map_dir.join(format!("{}.osu", case.map));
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

    let mut data = read_json(&case.judge_path)?;
    let judge = parse_judge(&data).map_err(|e| format!("{}: {e}", case.judge_path.display()))?;
    let step_ms = data["step_ms"].as_f64().filter(|v| v.is_finite() && *v > 0.0).ok_or("invalid oracle step_ms")?;
    if std::env::var_os("OSU_DIFF_MAPS").is_none() && step_ms != osu_judge::HOST_STEP_MS {
        return Err(format!("unexpected canonical host step {step_ms} ms"));
    }
    let input_passes = match data.get_mut("input_passes") {
        Some(v) => Some(v.as_array_mut().map(std::mem::take).ok_or("malformed input_passes")?),
        None if std::env::var_os("OSU_DIFF_REQUIRE_INPUT").is_some() => return Err("oracle trace missing input_passes".into()),
        None => None,
    };
    let load_frames = |p: &Path, profile: &str| {
        let doc = read_json(p)?;
        let frames = parse_frames(&doc).map_err(|e| format!("{}: {e}", p.display()))?;
        if input_passes.is_some() && (doc["lazer_version"] != osu_core::golden::LAZER_VERSION
            || frames.map_md5 != judge.map_md5 || frames.profile != profile || frames.mods != judge.mods)
        {
            return Err(format!("{} does not belong to this traced play", p.display()));
        }
        Ok(frames.frames)
    };
    if input_passes.is_some() && (data["lazer_version"] != osu_core::golden::LAZER_VERSION
        || judge.map_md5 != osu_core::golden::md5_hex(&map_bytes) || judge.profile != case.profile || judge.mods != case.mods)
    {
        return Err(format!("{} has the wrong map, mods, profile or lazer version", case.name));
    }
    let mut frames = load_frames(&frames_path, &case.profile)?;
    let passes = judge.passes.clone().ok_or_else(|| format!("{} records no `passes`; regenerate it with the current oracle", case.name))?;

    let (core_mods, conditions) = split_play_mods(&judge.mods);
    let mods = Mods::from_codes(&core_mods).map_err(|e| format!("mods {:?}: {e:?}", judge.mods))?;
    let map = Arc::new(load_playable(&map_bytes, &mods).map_err(|e| format!("{}: {e:?}", map_path.display()))?);

    // Relax: lazer's judge run takes the replay as a legacy score, whose frames carry no key presses with Relax on (the mod presses by itself).
    if map.mods.assist.relax {
        for f in &mut frames {
            f.left = false;
            f.right = false;
        }
    }

    // Autopilot follows the frames of lazer's own auto player for the same map and mods: the autoplay golden of the same tag.
    let autopilot = if map.mods.assist.autopilot {
        let p = golden.join(format!("{}.{}.autoplay.json", case.map, case.mods));
        Some(load_frames(&p, "auto")?)
    } else {
        None
    };

    Ok(Loaded { judge, frames, autopilot, map, passes, step_ms, conditions, input_passes })
}

fn run_case(root: &Path, case: &Case) -> Result<(Verdict, Vec<String>), String> {
    let l = load_case(root, case)?;
    let mut mismatch = None;
    let ours = if let Some(trace) = &l.input_passes {
        if trace.len() != l.passes.len() || trace.is_empty() {
            return Err(format!("{} input samples for {} passes", trace.len(), l.passes.len()));
        }
        let sliders: Vec<_> = l.map.objects.iter().enumerate().filter_map(|(i, o)| matches!(o.kind, osu_core::HitObjectKind::Slider(_)).then_some(i)).collect();
        let mut rows = trace.iter().enumerate();
        let outcome = osu_judge::run_replay_at_observed(Arc::clone(&l.map), &l.frames, l.autopilot.as_deref(), l.conditions, &l.passes, |f, judge| {
            let Some((i, row)) = rows.next() else {
                mismatch.get_or_insert_with(|| format!("unexpected extra Rust pass at {} ms", f.time));
                return;
            };
            if mismatch.is_none() {
                let tracked = sliders.iter().copied().filter(|&index| judge.slider_tracking(index) == Some(true));
                mismatch = differential::input_difference(row, f, tracked).map(|why| format!("input pass {i} at {} ms: {why}", f.time));
            }
        });
        if let Some((i, _)) = rows.next() {
            return Err(format!("Rust stopped before input pass {i} of {}", trace.len()));
        }
        outcome
    } else {
        run_replay_at_conditions(Arc::clone(&l.map), &l.frames, l.autopilot.as_deref(), l.conditions, &l.passes)
    };
    let mut verdict = compare(&l.judge, &ours, &l.map);
    if mismatch.is_some() {
        verdict.structural += 1;
        verdict.first_mismatch = mismatch;
    }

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
fn a_replay_seek_keeps_the_slider_press_at_a_even_if_the_next_frame_is_after_release() {
    let root = repo_root();
    let case = find_cases(&root.join("reference/golden")).into_iter().find(|c| c.name == "repeat_sliders.NM.sliders.judge.json").unwrap();
    let Loaded { judge, frames, map, .. } = load_case(&root, &case).unwrap();
    // The recorded press at A lasts only 14.59 ms. At 60 Hz the next host frame can
    // already be past the release, but the head must get the same result as in full play.
    let a = 166_157.0;
    let head = judge.judgements.iter().find(|j| j.time == a && j.nested == Some(osu_judge::NestedKind::Head)).unwrap();
    assert_eq!(head.time_offset, 0.0);
    let mut stepper = osu_judge::ReplayStepper::new(&frames, map.objects[0].start_time - 2000.0);
    let mut player = osu_judge::Judge::new(map);
    for delay in [16.0, 0.0, 1.0, 80.0] {
        player.seek(a);
        stepper.seek(a);
        let mut out = Vec::new();
        stepper.step(a + delay, |f| player.update(f.time, osu_core::Vec2::new(f.x, f.y), f.left, f.right, &mut out));
        let actual = out.first().unwrap_or_else(|| panic!("no slider head after {delay} ms"));
        assert_eq!((actual.index, actual.nested, actual.result, actual.time), (head.index, head.nested, head.result, head.time));
        assert_eq!(actual.time_offset, head.time_offset);
    }
}

#[path = "differential.rs"]
mod differential;

#[test]
fn every_judge_file_matches_lazer() {
    let (root, cases) = cases();
    let mut failed = Vec::new();
    let mut report = String::new();
    let mut worst_health: f64 = 0.0;

    for case in &cases {
        match run_case(&root, case) {
            Ok((v, context)) => match &v.first_mismatch {
                None => {
                    writeln!(
                        report,
                        "PASS {} ({} judgements, every time offset within {TIME_TOLERANCE} ms; score and health match, largest health difference {:e})",
                        case.name, v.judgements, v.health_max_diff
                    )
                    .unwrap();
                    worst_health = worst_health.max(v.health_max_diff);
                }
                Some(msg) => {
                    writeln!(
                        report,
                        "FAIL {}: first mismatch: {msg}\n    ({} judgements; {} structural, {} offset mismatches, {} score/health mismatches)",
                        case.name, v.judgements, v.structural, v.offset_strict, v.score_health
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
    println!("largest health difference over all matching files (judgements, passes, drain rate): {worst_health:e}");

    assert!(failed.is_empty(), "{} judge files do not match lazer: {}", failed.len(), failed.join(", "));
}

/// The crate's own pass generator (the capture's host step, drift recovery of the gameplay clock, replay frame times)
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

        let zero_offset = !cfg!(windows) && std::env::var_os("OSU_DIFF_MAPS").is_some();
        let ours = if zero_offset || l.step_ms != osu_judge::HOST_STEP_MS {
            // Fresh local captures use the host's audio offset. The checked-in captures use Windows.
            let first = &l.map.objects[0];
            let driver = if zero_offset {
                osu_judge::ReplayPasses::new_with_offset(&l.frames, first.start_time, first.time_preempt, l.step_ms, l.map.mods.rate, 0.0)
            } else {
                osu_judge::ReplayPasses::new_with_rate(&l.frames, first.start_time, first.time_preempt, l.step_ms, l.map.mods.rate)
            };
            // The headless judge records the initial zero-time pass before the track advances.
            let initial = (zero_offset && first.start_time >= first.time_preempt.max(2000.0)).then_some(0.0);
            let times: Vec<_> = initial.into_iter().chain(driver.map(|p| p.time)).take(l.passes.len()).collect();
            let replay = |ts: &[f64]| run_replay_at_conditions(l.map.clone(), &l.frames, l.autopilot.as_deref(), l.conditions, ts);
            let result = replay(&times);
            assert!(result.finished && !times.is_empty(), "{}: unfinished generated play", case.name);
            assert!(!replay(&times[..times.len() - 1]).finished, "{}: extra passes after completion", case.name);
            result
        } else {
            run_replay_conditions(Arc::clone(&l.map), &l.frames, l.autopilot.as_deref(), l.conditions, &mut |_, _| {})
        };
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
        let verdict = compare(&l.judge, &ours, &l.map);
        if let Some(m) = verdict.first_mismatch {
            println!("FAIL {}: generated play differs from lazer: {m}", case.name);
            if failed.last() != Some(&case.name) {
                failed.push(case.name.clone());
            }
        }
    }

    println!("{} of {} cases generate lazer's passes and judgements", cases.len() - failed.len(), cases.len());
    assert!(failed.is_empty(), "{} files: {}", failed.len(), failed.join(", "));
}

/// `StartTimeOrderedHitPolicy` (lazer's policy of a play without the Classic mod's note lock) against the oracle: the plain-mod
/// `notelock` and `mixed` replays of `reference/golden` press a later circle while an earlier one is still hittable.
///
/// The test shows three things: (1) every such file matches lazer judgement for judgement; (2) the files do reach the policy: lazer's
/// list holds an earlier circle judged Miss in the same pass as the hit of a later one (`HandleHit`: "miss every earlier object still
/// waiting"), and there are enough of them; (3) the oracle can tell this policy from the other one: the same replay judged with
/// `LegacyHitPolicy` (the Classic note lock) disagrees with lazer's list, so the match is not an accident of the replay.
#[test]
fn start_time_ordered_hit_policy_matches_lazer() {
    let (root, cases) = cases();
    let plain: Vec<&Case> = cases.iter().filter(|c| c.mods == "NM" && (c.profile == "notelock" || c.profile == "mixed")).collect();
    assert!(plain.len() >= 4, "found {} plain-mod notelock/mixed judge files", plain.len());
    let mut blocked_hits = 0;
    let mut told_apart = 0;
    for case in &plain {
        let (v, _) = run_case(&root, case).unwrap_or_else(|e| panic!("{}: {e}", case.name));
        assert!(v.first_mismatch.is_none(), "{}: {:?}", case.name, v.first_mismatch);

        let l = load_case(&root, case).unwrap();
        let records = &l.judge.score_health.as_ref().expect("score and health records").records;
        let js = &l.judge.judgements;
        // an earlier circle's Miss in the pass of a later circle's hit
        for (a, b) in js.iter().zip(js.iter().skip(1)).zip(records.iter().zip(records.iter().skip(1))).map(|((a, b), (ra, rb))| ((a, ra), (b, rb))).filter(|((_, ra), (_, rb))| ra.pass == rb.pass).map(|((a, _), (b, _))| (a, b)) {
            if a.nested.is_none() && b.nested.is_none() && a.index < b.index && a.result == osu_judge::HitResult::Miss && b.result != osu_judge::HitResult::Miss {
                blocked_hits += 1;
            }
        }

        // the same replay under the Classic note lock only
        let mut map = (*l.map).clone();
        map.mods.classic = Some(osu_core::ClassicMod { no_slider_head_accuracy: false, classic_note_lock: true, always_play_tail_sample: false, fade_hit_circle_early: false, classic_health: false });
        let legacy = run_replay_at_conditions(Arc::new(map), &l.frames, l.autopilot.as_deref(), l.conditions, &l.passes);
        let same = legacy.judgements.len() == js.len() && legacy.judgements.iter().zip(js).all(|(o, g)| o.index == g.index && o.nested == g.nested && o.result == g.result && (o.time_offset - g.time_offset).abs() <= TIME_TOLERANCE);
        if !same {
            told_apart += 1;
        }
    }
    println!("{} files, {blocked_hits} later hits that missed an earlier circle in the same pass, {told_apart} files the Classic note lock judges differently", plain.len());
    assert!(blocked_hits >= 3, "the replays only rarely reach the policy: {blocked_hits} events");
    assert!(told_apart >= 1, "the Classic note lock judges every replay the same: the files cannot tell the two policies apart");
}
