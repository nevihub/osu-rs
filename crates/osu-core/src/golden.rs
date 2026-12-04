//! Writes a [`PlayableBeatmap`] in the `objects` golden file format of `reference/golden/SCHEMA.md`.
//!
//! The same format is written by `tools/lazer-oracle` from lazer's own objects; tests compare the two.

use serde_json::{json, Map, Number, Value};

use crate::beatmap::{HitObject, HitObjectKind, NestedKind, PlayableBeatmap};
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
    root.insert("mods".into(), json!(map.mods.codes()));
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
