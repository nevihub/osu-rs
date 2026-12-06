//! Writes a [`PlayableBeatmap`] in the `objects` golden file format of `reference/golden/SCHEMA.md`.
//!
//! The same format is written by `tools/lazer-oracle` from lazer's own objects; tests compare the two.

use serde_json::{json, Map, Number, Value};

use crate::beatmap::{HitObject, HitObjectKind, NestedKind, PlayableBeatmap};
use crate::samples::{HitSample, SampleClass};
use crate::difficulty::HitWindows;
use crate::vec2::Vec2;

/// Version of lazer the golden files are made with (`reference/upstream.lock`).
pub const LAZER_VERSION: &str = "2026.1203.0";

/// A number the way the oracle writes an `f32`: the exact `f32` value widened to `f64`.
fn f32v(v: f32) -> Value {
    f64v(v as f64)
}

/// A finite `f64` as a JSON number; non-finite values (which JSON cannot hold) become `null`.
fn f64v(v: f64) -> Value {
    Number::from_f64(v).map_or(Value::Null, Value::Number)
}

fn hit_windows(w: &HitWindows) -> Value {
    json!({ "great": f64v(w.great), "ok": f64v(w.ok), "meh": f64v(w.meh), "miss": f64v(w.miss) })
}

fn pair(v: Vec2) -> Value {
    Value::Array(vec![f32v(v.x), f32v(v.y)])
}

/// MD5 of a file as 32 lower-case hex digits, the `map_md5` of a golden file.
pub fn md5_hex(bytes: &[u8]) -> String {
    format!("{:x}", md5::compute(bytes))
}

/// The `objects` golden document of a beatmap. `map_md5` is the MD5 of the `.osu` file.
pub fn objects_json(map: &PlayableBeatmap, map_md5: &str) -> Value {
    let d = &map.difficulty;
    let mut root = Map::new();
    root.insert("schema".into(), json!(1));
    root.insert("lazer_version".into(), json!(LAZER_VERSION));
    root.insert("map_md5".into(), json!(map_md5));
    root.insert("format_version".into(), json!(map.format_version));
    // the oracle lists Difficulty Adjust by its acronym, in alphabetical order with the others
    let mut codes = map.mods.codes();
    if !map.mods.overrides.is_empty() {
        codes.push("DA");
        codes.sort_unstable();
    }
    root.insert("mods".into(), json!(codes));
    root.insert(
        "difficulty".into(),
        json!({
            "cs": f32v(d.cs),
            "ar": f32v(d.ar),
            "od": f32v(d.od),
            "hp": f32v(d.hp),
            "slider_multiplier": f64v(d.slider_multiplier),
            "slider_tick_rate": f64v(d.slider_tick_rate),
        }),
    );
    root.insert(
        "objects".into(),
        Value::Array(map.objects.iter().enumerate().map(|(i, o)| object_json(i, o)).collect()),
    );
    Value::Object(root)
}

fn object_json(index: usize, o: &HitObject) -> Value {
    let kind = match o.kind {
        HitObjectKind::Circle => "circle",
        HitObjectKind::Slider(_) => "slider",
        HitObjectKind::Spinner(_) => "spinner",
    };
    let stacked = o.stacked_position();

    let mut m = Map::new();
    m.insert("index".into(), json!(index));
    m.insert("kind".into(), json!(kind));
    m.insert("start_time".into(), f64v(o.start_time));
    m.insert("end_time".into(), f64v(o.end_time));
    m.insert("x".into(), f32v(o.position.x));
    m.insert("y".into(), f32v(o.position.y));
    m.insert("stack_height".into(), json!(o.stack_height));
    m.insert("stacked_x".into(), f32v(stacked.x));
    m.insert("stacked_y".into(), f32v(stacked.y));
    m.insert("scale".into(), f32v(o.scale));
    m.insert("radius".into(), f64v(o.radius()));
    m.insert("time_preempt".into(), f64v(o.time_preempt));
    m.insert("time_fade_in".into(), f64v(o.time_fade_in));
    m.insert("new_combo".into(), json!(o.new_combo));
    m.insert("combo_index".into(), json!(o.combo_index));
    m.insert("combo_index_with_offsets".into(), json!(o.combo_index_with_offsets));
    m.insert("index_in_combo".into(), json!(o.index_in_combo));
    m.insert("last_in_combo".into(), json!(o.last_in_combo));
    m.insert("hit_windows".into(), o.hit_windows.as_ref().map_or(Value::Null, hit_windows));

    match &o.kind {
        HitObjectKind::Circle => {}
        HitObjectKind::Slider(s) => {
            let stacked_end = o.stacked_end_position();
            let path: Vec<Value> = s.path.path_to_progress(0.0, 1.0).into_iter().map(pair).collect();
            let position_at: Vec<Value> = (0..=20)
                .map(|i| {
                    // The progress is written so a reader uses the very same double.
                    let p = i as f64 / 20.0;
                    let v = s.path.position_at(p);
                    Value::Array(vec![f64v(p), f32v(v.x), f32v(v.y)])
                })
                .collect();
            let nested: Vec<Value> = s
                .nested
                .iter()
                .map(|n| {
                    let kind = match n.kind {
                        NestedKind::Head => "head",
                        NestedKind::Tick => "tick",
                        NestedKind::Repeat => "repeat",
                        NestedKind::Tail => "tail",
                    };
                    json!({
                        "kind": kind,
                        "time": f64v(n.start_time),
                        "x": f32v(n.position.x),
                        "y": f32v(n.position.y),
                        "span_index": n.span_index,
                    })
                })
                .collect();

            m.insert(
                "slider".into(),
                json!({
                    "distance": f64v(s.path.distance()),
                    "velocity": f64v(s.velocity),
                    "tick_distance": f64v(s.tick_distance),
                    "span_count": s.span_count(),
                    "span_duration": f64v(s.span_duration),
                    "end_x": f32v(s.end_position.x),
                    "end_y": f32v(s.end_position.y),
                    "stacked_end_x": f32v(stacked_end.x),
                    "stacked_end_y": f32v(stacked_end.y),
                    "path": path,
                    "position_at": position_at,
                    "nested": nested,
                }),
            );
        }
        HitObjectKind::Spinner(s) => {
            m.insert(
                "spinner".into(),
                json!({
                    "duration": f64v(s.duration),
                    "spins_required": s.spins_required,
                    "maximum_bonus_spins": s.maximum_bonus_spins,
                    "spins_required_for_bonus": s.spins_required_for_bonus(),
                }),
            );
        }
    }

    Value::Object(m)
}

/// lazer: DrawableHitObject.MINIMUM_SAMPLE_VOLUME, the `minimum_volume` of a `samples` file.
pub const MINIMUM_SAMPLE_VOLUME: i32 = 5;

fn sample_json(s: &HitSample) -> Value {
    let class = match s.class {
        SampleClass::File => "file",
        SampleClass::Legacy => "legacy",
        SampleClass::Plain => "plain",
    };
    let legacy = s.class != SampleClass::Plain;

    json!({
        "name": s.name.as_str(),
        "bank": s.bank.to_string(),
        "suffix": s.suffix.map_or(Value::Null, |n| json!(n.to_string())),
        "volume": s.volume,
        "lookup": s.lookup_names().map(|n| n.to_string()).collect::<Vec<_>>(),
        "class": class,
        "custom_bank": s.custom_bank().map_or(Value::Null, |n| json!(n)),
        "layered": if legacy { json!(s.layered) } else { Value::Null },
        "bank_specified": if legacy { json!(s.bank_specified) } else { Value::Null },
        "editor_auto_bank": s.editor_auto_bank,
        "use_beatmap_samples": s.use_beatmap_samples,
        "filename": s.filename.as_deref().map_or(Value::Null, |f| json!(f)),
    })
}

fn samples_array(samples: &[HitSample]) -> Value {
    Value::Array(samples.iter().map(sample_json).collect())
}

/// A group of samples as the `samples` format writes it, without the `plays` word (only lazer's
/// drawables know when a sound plays; see SCHEMA.md).
fn group(samples: &[HitSample]) -> Value {
    json!({ "samples": samples_array(samples) })
}

/// The `samples` golden document of a beatmap: every sample of every object and nested object, with the
/// file names lazer looks up. The `plays` words of the oracle's file are not written.
pub fn samples_json(map: &PlayableBeatmap, map_md5: &str) -> Value {
    let mut root = Map::new();
    root.insert("schema".into(), json!(1));
    root.insert("lazer_version".into(), json!(LAZER_VERSION));
    root.insert("map_md5".into(), json!(map_md5));
    root.insert("format_version".into(), json!(map.format_version));
    root.insert("mods".into(), json!(map.mods.codes()));
    root.insert("minimum_volume".into(), json!(MINIMUM_SAMPLE_VOLUME));
    root.insert(
        "objects".into(),
        Value::Array(map.objects.iter().enumerate().map(|(i, o)| object_samples_json(i, o)).collect()),
    );
    Value::Object(root)
}

fn object_samples_json(index: usize, o: &HitObject) -> Value {
    let mut m = Map::new();
    m.insert("index".into(), json!(index));
    m.insert("start_time".into(), f64v(o.start_time));
    m.insert("end_time".into(), f64v(o.end_time));
    m.insert("samples".into(), samples_array(&o.samples));

    match &o.kind {
        HitObjectKind::Circle => {
            m.insert("kind".into(), json!("circle"));
        }
        HitObjectKind::Slider(s) => {
            m.insert("kind".into(), json!("slider"));
            m.insert("node_samples".into(), Value::Array(s.node_samples.iter().map(|n| samples_array(n)).collect()));
            m.insert("tail".into(), group(&s.tail_samples));
            m.insert("sliding".into(), group(&s.sliding_samples));
            let nested: Vec<Value> = s
                .nested
                .iter()
                .enumerate()
                .map(|(i, n)| {
                    let kind = match n.kind {
                        NestedKind::Head => "head",
                        NestedKind::Tick => "tick",
                        NestedKind::Repeat => "repeat",
                        NestedKind::Tail => "tail",
                    };
                    json!({ "kind": kind, "time": f64v(n.start_time), "samples": samples_array(s.nested_samples(i)) })
                })
                .collect();
            m.insert("nested".into(), Value::Array(nested));
        }
        HitObjectKind::Spinner(s) => {
            m.insert("kind".into(), json!("spinner"));
            m.insert("spinning".into(), group(&s.spinning_samples));
            m.insert("bonus_max".into(), group(std::slice::from_ref(&s.bonus_max_sample)));
            let nested: Vec<Value> = s
                .ticks
                .iter()
                .enumerate()
                .map(|(i, t)| {
                    let kind = if t.bonus { "bonus_tick" } else { "tick" };
                    json!({ "kind": kind, "time": f64v(t.start_time), "samples": samples_array(s.tick_samples(i)) })
                })
                .collect();
            m.insert("nested".into(), Value::Array(nested));
        }
    }

    Value::Object(m)
}
