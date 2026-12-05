//! Builds the trees of `tests/fixtures/framework.json` and compares every drawable at every sample time with the oracle's answer
//! (`reference/golden/ui-framework/framework.json`, written by `lazer-oracle framework-fixtures`): quads within 1e-3 px,
//! alpha and colours within 1e-3 (the task allows 1/255), same present / alive / blending, same tree shape.
//! Without the golden file the test prints why and passes (golden files are not in git; see reference/golden/SCHEMA.md).

mod common;

use osu_ui::*;
use serde_json::Value as Json;
use std::path::PathBuf;

fn root_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn num(v: &Json) -> f32 {
    v.as_f64().unwrap_or_else(|| panic!("number expected, got {v}")) as f32
}

fn vec2(v: &Json) -> Vec2 {
    v2(num(&v[0]), num(&v[1]))
}

// [top, right, bottom, left]
fn margin(v: &Json) -> MarginPadding {
    MarginPadding { top: num(&v[0]), right: num(&v[1]), bottom: num(&v[2]), left: num(&v[3]) }
}

fn c4(v: &Json) -> Color4 {
    Color4::new(num(&v[0]), num(&v[1]), num(&v[2]), num(&v[3]))
}

fn colour(v: &Json) -> ColourInfo {
    if v.is_array() {
        return ColourInfo::from_color4(c4(v));
    }
    if let Some(h) = v.get("horizontal") {
        return ColourInfo::gradient_horizontal(SrgbColour(c4(&h[0])), SrgbColour(c4(&h[1])));
    }
    if let Some(h) = v.get("vertical") {
        return ColourInfo::gradient_vertical(SrgbColour(c4(&h[0])), SrgbColour(c4(&h[1])));
    }
    panic!("bad colour {v}");
}

fn str_of<'a>(v: &'a Json, key: &str) -> Option<&'a str> {
    v.get(key).map(|x| x.as_str().unwrap_or_else(|| panic!("{key} must be a string")))
}

/// Builds the spec node `s` as a child of `parent` (or onto the tree's root when `parent` is `None`) in the order the oracle sets properties.
fn build(tree: &mut Tree, parent: Option<NodeId>, s: &Json, rewind: bool, list: &mut Vec<(NodeId, Json)>) -> NodeId {
    let kind = match str_of(s, "type").expect("type") {
        "Container" => Kind::Container,
        "Box" => Kind::Box,
        "FillFlowContainer" => Kind::FillFlow,
        other => panic!("unknown type {other}"),
    };
    let depth = s.get("depth").map(num).unwrap_or(0.0);
    let id = match parent {
        None => {
            assert!(kind == Kind::Container);
            if rewind {
                tree.set_remove_completed_transforms(tree.root(), false);
            }
            tree.root()
        }
        Some(p) => tree.add_with_depth(p, kind, depth),
    };

    if let Some(v) = str_of(s, "relative_size_axes") {
        tree.set_relative_size_axes(id, Axes::parse(v));
    }
    if let Some(v) = str_of(s, "relative_position_axes") {
        tree.set_relative_position_axes(id, Axes::parse(v));
    }
    if let Some(v) = str_of(s, "fill_mode") {
        tree.set_fill_mode(id, FillMode::parse(v));
    }
    if let Some(v) = s.get("fill_aspect_ratio") {
        tree.set_fill_aspect_ratio(id, num(v));
    }
    if let Some(v) = str_of(s, "name") {
        tree.set_name(id, v);
    }
    if let Some(v) = s.get("size") {
        tree.set_size(id, vec2(v));
    }
    if let Some(v) = s.get("position") {
        tree.set_position(id, vec2(v));
    }
    if let Some(v) = str_of(s, "anchor") {
        tree.set_anchor(id, Anchor::parse(v));
    }
    if let Some(v) = str_of(s, "origin") {
        tree.set_origin(id, Anchor::parse(v));
    }
    if let Some(v) = s.get("origin_position") {
        tree.set_origin_position(id, vec2(v));
    }
    if let Some(v) = s.get("relative_anchor_position") {
        tree.set_relative_anchor_position(id, vec2(v));
    }
    if let Some(v) = s.get("scale") {
        tree.set_scale(id, vec2(v));
    }
    if let Some(v) = s.get("rotation") {
        tree.set_rotation(id, num(v));
    }
    if let Some(v) = s.get("shear") {
        tree.set_shear(id, vec2(v));
    }
    if let Some(v) = s.get("margin") {
        tree.set_margin(id, margin(v));
    }
    if let Some(v) = s.get("colour") {
        tree.set_colour(id, colour(v));
    }
    if let Some(v) = s.get("alpha") {
        tree.set_alpha(id, num(v));
    }
    if let Some(v) = s.get("always_present") {
        tree.set_always_present(id, v.as_bool().expect("bool"));
    }
    if let Some(v) = s.get("lifetime_start") {
        let end = s.get("lifetime_end").map(|e| e.as_f64().expect("number")).unwrap_or(f64::MAX);
        tree.set_lifetime(id, v.as_f64().expect("number"), end);
    } else if let Some(v) = s.get("lifetime_end") {
        tree.set_lifetime(id, f64::MIN, v.as_f64().expect("number"));
    }
    if let Some(v) = str_of(s, "bypass_auto_size_axes") {
        tree.set_bypass_auto_size_axes(id, Axes::parse(v));
    }
    if let Some(v) = str_of(s, "blending") {
        tree.set_blending(
            id,
            match v {
                "additive" => BlendingParameters::ADDITIVE,
                "mixture" => BlendingParameters::MIXTURE,
                "none" => BlendingParameters::NONE,
                other => panic!("unknown blending {other}"),
            },
        );
    }

    if kind.is_composite() {
        if let Some(v) = s.get("padding") {
            tree.set_padding(id, margin(v));
        }
        if let Some(v) = s.get("relative_child_size") {
            tree.set_relative_child_size(id, vec2(v));
        }
        if let Some(v) = s.get("relative_child_offset") {
            tree.set_relative_child_offset(id, vec2(v));
        }
        if let Some(v) = s.get("masking") {
            tree.set_masking(id, v.as_bool().expect("bool"));
        }
        if let Some(v) = s.get("corner_radius") {
            tree.set_corner_radius(id, num(v));
        }
        if let Some(v) = s.get("corner_exponent") {
            tree.set_corner_exponent(id, num(v));
        }
        if let Some(v) = s.get("border_thickness") {
            tree.set_border_thickness(id, num(v));
        }
        if let Some(v) = s.get("border_colour") {
            tree.set_border_colour(id, colour(v));
        }
        if let Some(v) = str_of(s, "auto_size_axes") {
            tree.set_auto_size_axes(id, Axes::parse(v));
        }
        if kind == Kind::FillFlow {
            if let Some(v) = str_of(s, "direction") {
                tree.set_direction(id, FillDirection::parse(v));
            }
            if let Some(v) = s.get("spacing") {
                tree.set_spacing(id, vec2(v));
            }
            if let Some(v) = s.get("maximum_size") {
                tree.set_maximum_size(id, vec2(v));
            }
        }
        if let Some(kids) = s.get("children") {
            for k in kids.as_array().expect("children array") {
                build(tree, Some(id), k, rewind, list);
            }
        }
    }
    list.push((id, s.clone()));
    id
}

fn op_of(st: &Json) -> Op {
    let duration = st.get("duration").map(|d| d.as_f64().expect("number")).unwrap_or(0.0);
    let easing = str_of(st, "easing").map(Easing::parse).unwrap_or(Easing::None);
    let value = || st.get("value").unwrap_or_else(|| panic!("value missing in {st}"));
    match str_of(st, "op").expect("op") {
        "FadeTo" => Op::FadeTo { alpha: num(value()), duration, easing },
        "FadeIn" => Op::FadeIn { duration, easing },
        "FadeOut" => Op::FadeOut { duration, easing },
        "FadeInFromZero" => Op::FadeInFromZero { duration, easing },
        "FadeOutFromOne" => Op::FadeOutFromOne { duration, easing },
        "FadeColour" => Op::FadeColour { colour: colour(value()), duration, easing },
        "RotateTo" => Op::RotateTo { rotation: num(value()), duration, easing },
        "ScaleTo" => Op::ScaleTo { scale: vec2(value()), duration, easing },
        "ResizeTo" => Op::ResizeTo { size: vec2(value()), duration, easing },
        "ResizeWidthTo" => Op::ResizeWidthTo { width: num(value()), duration, easing },
        "ResizeHeightTo" => Op::ResizeHeightTo { height: num(value()), duration, easing },
        "MoveTo" => Op::MoveTo { position: vec2(value()), duration, easing },
        "MoveToX" => Op::MoveToX { x: num(value()), duration, easing },
        "MoveToY" => Op::MoveToY { y: num(value()), duration, easing },
        "MoveToOffset" => Op::MoveToOffset { offset: vec2(value()), duration, easing },
        other => panic!("unknown op {other}"),
    }
}

fn apply_transforms(tree: &mut Tree, node: NodeId, steps: &Json) {
    let mut seq: Option<SeqId> = None;
    for st in steps.as_array().expect("transforms array") {
        let name = str_of(st, "op").expect("op");
        let duration = st.get("duration").map(|d| d.as_f64().expect("number")).unwrap_or(0.0);
        seq = Some(match name {
            "Delay" => match seq {
                None => tree.delay(node, duration),
                Some(s) => tree.seq_delay(s, duration),
            },
            "Then" => tree.seq_then(seq.expect("Then needs a sequence"), st.get("delay").map(|d| d.as_f64().expect("number")).unwrap_or(0.0)),
            "Loop" => {
                let s = seq.expect("Loop needs a sequence");
                let pause = st.get("pause").map(|d| d.as_f64().expect("number")).unwrap_or(0.0);
                let iterations = st.get("iterations").map(|i| i.as_i64().expect("integer") as i32);
                if let Some(ops) = st.get("ops") {
                    let ops: Vec<Op> = ops.as_array().expect("ops array").iter().map(op_of).collect();
                    tree.seq_loop_ops(s, pause, iterations, &ops)
                } else if let Some(n) = iterations {
                    tree.seq_loop_n(s, pause, n)
                } else {
                    tree.seq_loop(s, pause)
                }
            }
            _ => match seq {
                None => tree.apply_op(node, op_of(st)),
                Some(s) => tree.seq_append_op(s, op_of(st)),
            },
        });
    }
}

const TOL_PX: f32 = 1e-3;
const TOL_COLOUR: f32 = 1e-3;

fn close(a: f32, b: f32, tol: f32) -> bool {
    (a - b).abs() <= tol + 1e-5 * a.abs().max(b.abs())
}

/// A JSON number or the strings "inf", "-inf", "nan" as the oracle writes them.
fn fnum(v: &Json) -> f32 {
    match v {
        Json::String(s) => match s.as_str() {
            "inf" => f32::INFINITY,
            "-inf" => f32::NEG_INFINITY,
            _ => f32::NAN,
        },
        other => num(other),
    }
}

fn compare_floats(out: &mut Vec<String>, what: &str, ours: &Json, golden: &Json, tol: f32) {
    let (a, b): (Vec<f32>, Vec<f32>) = match (ours.as_array(), golden.as_array()) {
        (Some(a), Some(b)) => (a.iter().map(fnum).collect(), b.iter().map(fnum).collect()),
        _ => {
            if ours != golden {
                out.push(format!("{what}: ours {ours} golden {golden}"));
            }
            return;
        }
    };
    if a.len() != b.len() || a.iter().zip(&b).any(|(x, y)| !close(*x, *y, tol)) {
        out.push(format!("{what}: ours {ours} golden {golden}"));
    }
}

fn compare_colour(out: &mut Vec<String>, what: &str, ours: &Json, golden: &Json) {
    if ours.is_array() && golden.is_array() {
        compare_floats(out, what, ours, golden, TOL_COLOUR);
    } else if ours.is_object() && golden.is_object() {
        for k in ["tl", "tr", "bl", "br"] {
            compare_floats(out, &format!("{what}.{k}"), &ours[k], &golden[k], TOL_COLOUR);
        }
    } else {
        out.push(format!("{what}: ours {ours} golden {golden}"));
    }
}

fn compare_node(out: &mut Vec<String>, ours: &Json, golden: &Json) {
    for key in ["path", "type", "name", "present", "alive", "blending", "anchor", "origin"] {
        // the oracle's rewinding root is a subclass of Container; the type name is the only difference
        let golden_value = if key == "type" && golden.get(key).and_then(|t| t.as_str()) == Some("RewindContainer") { Some(&ours["type"]) } else { golden.get(key) };
        if ours.get(key) != golden_value {
            out.push(format!("{key}: ours {} golden {}", ours.get(key).unwrap_or(&Json::Null), golden.get(key).unwrap_or(&Json::Null)));
        }
    }
    compare_floats(out, "alpha", &ours["alpha"], &golden["alpha"], TOL_COLOUR);
    compare_floats(out, "z", &ours["z"], &golden["z"], 0.0);
    compare_floats(out, "quad", &ours["quad"], &golden["quad"], TOL_PX);
    compare_floats(out, "draw_size", &ours["draw_size"], &golden["draw_size"], TOL_PX);
    compare_floats(out, "position", &ours["position"], &golden["position"], TOL_PX);
    compare_floats(out, "size", &ours["size"], &golden["size"], TOL_PX);
    compare_colour(out, "draw_colour", &ours["draw_colour"], &golden["draw_colour"]);
}

fn preorder(tree: &Tree, id: NodeId, out: &mut Vec<NodeId>) {
    out.push(id);
    for c in &tree.node(id).children {
        preorder(tree, *c, out);
    }
}

fn run_fixture(spec: &Json, reference: bool) -> Vec<Json> {
    let rewind = spec.get("rewind").and_then(|r| r.as_bool()).unwrap_or(false);
    let mut tree = Tree::new();
    tree.set_reference_mode(reference);
    let mut list = Vec::new();
    let root = tree.root();
    build(&mut tree, None, &spec["tree"], rewind, &mut list);
    for (id, s) in &list {
        if let Some(t) = s.get("transforms") {
            apply_transforms(&mut tree, *id, t);
        }
    }
    let _ = root;
    let mut result = Vec::new();
    for t in spec["samples"].as_array().expect("samples") {
        let time = t.as_f64().expect("number");
        tree.set_clock_time(ClockId(0), time);
        tree.update();
        if !reference {
            common::assert_caches_and_emit(&tree, &format!("{} t={time}", spec["name"].as_str().unwrap_or("?")));
        }
        let mut lines = Vec::new();
        dump::dump(&tree, tree.root(), &mut lines);
        let nodes: Vec<Json> = lines.iter().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("bad dump line {l}: {e}"))).collect();
        let mut sample = serde_json::json!({ "time": time, "nodes": nodes });
        if let Some(probes) = spec.get("probes") {
            let mut order = Vec::new();
            preorder(&tree, tree.root(), &mut order);
            let hits: Vec<Json> = probes.as_array().expect("probes").iter().map(|p| {
                let pos = vec2(p);
                let hit: Vec<usize> = order.iter().enumerate().filter(|(_, id)| tree.receive_positional_input_at(**id, pos)).map(|(i, _)| i).collect();
                serde_json::json!(hit)
            }).collect();
            sample["hits"] = Json::Array(hits);
        }
        result.push(sample);
    }
    result
}

#[test]
fn framework_fixtures_match_oracle() {
    let spec_path = root_dir().join("tests/fixtures/framework.json");
    let golden_path = root_dir().join("../../reference/golden/ui-framework/framework.json");
    if !golden_path.exists() {
        eprintln!("SKIPPED framework_fixtures_match_oracle: {} is missing. Make it with: lazer-oracle framework-fixtures crates/osu-ui/tests/fixtures/framework.json -o reference/golden/ui-framework/framework.json", golden_path.display());
        return;
    }
    let spec: Json = serde_json::from_str(&std::fs::read_to_string(&spec_path).expect("read spec")).expect("parse spec");
    let golden: Json = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("read golden")).expect("parse golden");
    let specs = spec["fixtures"].as_array().expect("fixtures");
    let goldens = golden["fixtures"].as_array().expect("golden fixtures");
    assert_eq!(specs.len(), goldens.len(), "the golden file was made from another spec: re-run the oracle");

    let only = std::env::var("OSU_UI_FIXTURE").ok();
    let mut report = Vec::new();
    let mut compared = 0usize;
    for (s, g) in specs.iter().zip(goldens) {
        let name = s["name"].as_str().expect("name");
        assert_eq!(g["name"].as_str(), Some(name), "fixture order differs: re-run the oracle");
        if only.as_deref().is_some_and(|o| o != name) {
            continue;
        }
        let ours = run_fixture(s, false);
        let gold = g["samples"].as_array().expect("golden samples");
        assert_eq!(ours.len(), gold.len(), "{name}: sample count");
        let mut fixture_errors: Vec<String> = Vec::new();
        for (o, gs) in ours.iter().zip(gold) {
            let time = o["time"].as_f64().unwrap_or(f64::NAN);
            let (on, gn) = (o["nodes"].as_array().expect("nodes"), gs["nodes"].as_array().expect("nodes"));
            if on.len() != gn.len() {
                fixture_errors.push(format!("t={time}: node count ours {} golden {}", on.len(), gn.len()));
                continue;
            }
            if o.get("hits") != gs.get("hits") {
                fixture_errors.push(format!("t={time}: positional hits ours {} golden {}", o.get("hits").unwrap_or(&Json::Null), gs.get("hits").unwrap_or(&Json::Null)));
            }
            for (a, b) in on.iter().zip(gn) {
                compared += 1;
                let mut errs = Vec::new();
                compare_node(&mut errs, a, b);
                for e in errs {
                    fixture_errors.push(format!("t={time} {} ({}): {e}", b["path"].as_str().unwrap_or("?"), b["name"].as_str().unwrap_or("")));
                }
            }
        }
        if !fixture_errors.is_empty() {
            let total = fixture_errors.len();
            fixture_errors.truncate(8);
            report.push(format!("fixture {name}: {total} mismatches, first:\n    {}", fixture_errors.join("\n    ")));
        }
    }
    assert!(report.is_empty(), "{} of {} fixtures differ from the oracle ({} nodes compared):\n{}", report.len(), specs.len(), compared, report.join("\n"));
    eprintln!("framework fixtures: {} fixtures, {} node snapshots match the oracle", specs.len(), compared);
}

/// The fast tree (caches, work lists, invalidation) gives exactly the same snapshots as reference mode (everything every frame).
#[test]
fn fixtures_are_identical_in_reference_mode() {
    let spec_path = root_dir().join("tests/fixtures/framework.json");
    let spec: Json = serde_json::from_str(&std::fs::read_to_string(&spec_path).expect("read spec")).expect("parse spec");
    for s in spec["fixtures"].as_array().expect("fixtures") {
        let (fast, reference) = (run_fixture(s, false), run_fixture(s, true));
        assert_eq!(fast, reference, "fixture {}: fast and reference mode differ", s["name"]);
    }
}
