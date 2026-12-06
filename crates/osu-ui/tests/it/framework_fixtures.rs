//! Builds the trees of `tests/fixtures/framework.json` and compares every drawable at every sample time with the oracle's answer
//! (`reference/golden/ui-framework/framework.json`, written by `lazer-oracle framework-fixtures`): quads within 1e-3 px,
//! alpha and colours within 1e-3 (the task allows 1/255), same present / alive / blending, same tree shape.
//! Without the golden file the test prints why and passes (golden files are not in git; see reference/golden/SCHEMA.md).
//!
//! The fixtures also cover what lazer's drawing needs: `SpriteText` (Torus fonts from `.assets/lazer`), `Sprite` textures, masking with
//! edge effects, and input (`"input": true`: scripted mouse / key inputs, the events every probe drawable is offered in order, and
//! who is focused / hovered / dragged after each frame). Geometry within 1e-3 px, colours within 1e-3, event order exact.

use crate::common;

use osu_ui::input::*;
use osu_ui::*;
use serde_json::Value as Json;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;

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

fn rect(v: &Json) -> RectF {
    RectF::new(num(&v[0]), num(&v[1]), num(&v[2]), num(&v[3]))
}

/// What the builder needs besides the tree.
struct Ctx {
    textures: TextureStore,
    list: Vec<(NodeId, Json)>,
    /// `DrawablePool` nodes of the spec by name.
    pools: HashMap<String, PoolId>,
}

fn new_ctx() -> Ctx {
    Ctx { textures: TextureStore::new(lazer_assets(), "resources", 2.0), list: Vec::new(), pools: HashMap::new() }
}

/// A few properties from a spec (`setup` of a pool get, `prepare` and `free` of a pool, the `set` op), as the oracle's `applyProps`.
fn apply_props(tree: &mut Tree, id: NodeId, s: &Json) {
    if let Some(v) = str_of(s, "name") {
        tree.set_name(id, v);
    }
    if let Some(v) = s.get("alpha") {
        tree.set_alpha(id, num(v));
    }
    if let Some(v) = s.get("x") {
        tree.set_x(id, num(v));
    }
    if let Some(v) = s.get("y") {
        tree.set_y(id, num(v));
    }
    if let Some(v) = s.get("position") {
        tree.set_position(id, vec2(v));
    }
    if let Some(v) = s.get("rotation") {
        tree.set_rotation(id, num(v));
    }
    if let Some(v) = s.get("scale") {
        tree.set_scale(id, vec2(v));
    }
    if let Some(v) = s.get("size") {
        tree.set_size(id, vec2(v));
    }
    if s.get("lifetime_start").is_some() || s.get("lifetime_end").is_some() {
        let n = tree.node(id);
        let start = s.get("lifetime_start").map(|v| v.as_f64().expect("number")).unwrap_or(n.lifetime_start);
        let end = s.get("lifetime_end").map(|v| v.as_f64().expect("number")).unwrap_or(n.lifetime_end);
        tree.set_lifetime(id, start, end);
    }
}

/// The oracle's `DrawablePool` of a spec: `initial` instances of a poolable holding the `template`, named `instance_name` + a counter.
fn make_pool(tree: &mut Tree, s: &Json) -> PoolId {
    let template = s["template"].clone();
    let base = str_of(s, "instance_name").unwrap_or("pooled").to_string();
    let mut counter = 0;
    let hook = |key: &str| -> Option<PoolHook> {
        let props = s.get(key)?.clone();
        Some(Box::new(move |tree: &mut Tree, id: NodeId| apply_props(tree, id, &props)))
    };
    let config = PoolConfig {
        initial_size: s["initial"].as_u64().expect("initial") as usize,
        maximum_size: s.get("max").map(|m| m.as_u64().expect("max") as usize),
        create: Box::new(move |tree: &mut Tree| {
            let id = tree.new_detached(Kind::Container);
            tree.set_name(id, &format!("{base}{counter}"));
            counter += 1;
            build_in(tree, Place::Child(id), &template, false, &mut new_ctx());
            id
        }),
        prepare_for_use: hook("prepare"),
        free_after_use: hook("free"),
    };
    tree.create_pool(config)
}

fn font_of(f: &Json) -> FontUsage {
    let typeface = match str_of(f, "typeface").unwrap_or("Torus") {
        "Torus" => Typeface::Torus,
        "Venera" => Typeface::Venera,
        other => panic!("unknown typeface {other}"),
    };
    let weight = match str_of(f, "weight").unwrap_or("Medium") {
        "Light" => FontWeight::Light,
        "Regular" => FontWeight::Regular,
        "Medium" => FontWeight::Medium,
        "SemiBold" => FontWeight::SemiBold,
        "Bold" => FontWeight::Bold,
        "Black" => FontWeight::Black,
        other => panic!("unknown weight {other}"),
    };
    OsuFont::get_font(
        typeface,
        f.get("size").map(num).unwrap_or(OsuFont::DEFAULT_FONT_SIZE),
        weight,
        f.get("italics").and_then(|v| v.as_bool()).unwrap_or(false),
        f.get("fixed_width").and_then(|v| v.as_bool()).unwrap_or(false),
    )
}

/// Where a spec node goes.
#[derive(Clone, Copy)]
enum Place {
    /// The tree's root.
    Root,
    /// A new child of the node.
    Child(NodeId),
    /// A node that already exists (the content of a grid cell).
    Slot(NodeId),
}

fn kind_of(s: &Json) -> Kind {
    match str_of(s, "type").expect("type") {
        "Container" | "KeyBindingContainer" | "TextFlowContainer" | "HitContainer" | "DrawablePool" | "LoadScriptContainer" => Kind::Container,
        "Box" => Kind::Box,
        "Sprite" => Kind::Sprite,
        "SpriteText" => Kind::Text,
        "FillFlowContainer" => Kind::FillFlow,
        "GridContainer" => Kind::Grid,
        other => panic!("unknown type {other}"),
    }
}

/// Builds the spec node `s` as a child of `parent` (or onto the tree's root when `parent` is `None`) in the order the oracle sets properties.
fn build(tree: &mut Tree, parent: Option<NodeId>, s: &Json, rewind: bool, ctx: &mut Ctx) -> NodeId {
    build_in(tree, parent.map_or(Place::Root, Place::Child), s, rewind, ctx)
}

/// The SpriteText properties of a spec (a node, or a part of a text flow).
fn configure_text(tree: &mut Tree, id: NodeId, s: &Json) {
    if let Some(f) = s.get("font") {
        tree.set_font(id, font_of(f));
    }
    if let Some(v) = str_of(s, "text") {
        tree.set_text(id, v);
    }
    if let Some(v) = s.get("shadow") {
        tree.set_shadow(id, v.as_bool().expect("bool"));
    }
    if let Some(v) = s.get("shadow_colour") {
        tree.set_shadow_colour(id, c4(v));
    }
    if let Some(v) = s.get("shadow_offset") {
        tree.set_shadow_offset(id, vec2(v));
    }
    if let Some(v) = s.get("spacing") {
        tree.set_spacing(id, vec2(v));
    }
    if let Some(v) = s.get("multiline") {
        tree.set_allow_multiline(id, v.as_bool().expect("bool"));
    }
    if let Some(v) = s.get("truncate") {
        tree.set_truncate(id, v.as_bool().expect("bool"));
    }
    if let Some(v) = str_of(s, "ellipsis") {
        tree.set_ellipsis_string(id, v);
    }
    if let Some(v) = s.get("use_full_glyph_height") {
        tree.set_use_full_glyph_height(id, v.as_bool().expect("bool"));
    }
    if let Some(v) = s.get("max_width") {
        tree.set_max_width(id, num(v));
    }
    if let Some(v) = s.get("padding") {
        tree.set_padding(id, margin(v));
    }
}

fn dimension(e: &Json) -> Dimension {
    let mode = match str_of(e, "mode").unwrap_or("Distributed") {
        "Distributed" => GridSizeMode::Distributed,
        "Relative" => GridSizeMode::Relative,
        "Absolute" => GridSizeMode::Absolute,
        "AutoSize" => GridSizeMode::AutoSize,
        other => panic!("unknown grid size mode {other}"),
    };
    Dimension::new(mode, e.get("size").map(num).unwrap_or(0.0), e.get("min_size").map(num).unwrap_or(0.0), e.get("max_size").map(num).unwrap_or(f32::MAX))
}

fn build_in(tree: &mut Tree, place: Place, s: &Json, rewind: bool, ctx: &mut Ctx) -> NodeId {
    let kind = kind_of(s);
    let depth = s.get("depth").map(num).unwrap_or(0.0);
    let id = match place {
        Place::Root => {
            assert!(kind == Kind::Container);
            if rewind {
                tree.set_remove_completed_transforms(tree.root(), false);
            }
            tree.root()
        }
        Place::Child(p) => tree.add_with_depth(p, kind, depth),
        Place::Slot(id) => id,
    };
    // a `DrawablePool` is a node of its own in the oracle's tree (it has no children of its own)
    if str_of(s, "type") == Some("DrawablePool") {
        let pool = make_pool(tree, s);
        if let Some(n) = str_of(s, "name") {
            ctx.pools.insert(n.to_string(), pool);
        }
    }
    // `new TextFlowContainer()`: the outer container gets its InnerFlow
    let text_flow = (str_of(s, "type") == Some("TextFlowContainer")).then(|| tree.make_text_flow(id, "TextFlowContainer"));

    if let Some(v) = str_of(s, "relative_size_axes") {
        tree.set_relative_size_axes(id, Axes::parse(v));
        // The oracle builds a drawable before it has a parent: setting the axes converts its size by a factor of 1 (a Box is 1 x 1
        // from the start), while here the parent already exists and converts by its size.
        if kind == Kind::Box && s.get("size").is_none() {
            let axes = Axes::parse(v);
            if axes.has(Axes::X) && s.get("width").is_none() {
                tree.set_width(id, 1.0);
            }
            if axes.has(Axes::Y) && s.get("height").is_none() {
                tree.set_height(id, 1.0);
            }
        }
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
    if let Some(v) = s.get("width") {
        tree.set_width(id, num(v));
    }
    if let Some(v) = s.get("height") {
        tree.set_height(id, num(v));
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

    if kind == Kind::Sprite || kind == Kind::Box {
        if let Some(v) = str_of(s, "texture_relative_size_axes") {
            tree.set_texture_relative_size_axes(id, Axes::parse(v));
        }
        if let Some(v) = s.get("texture_rectangle") {
            tree.set_texture_rectangle(id, rect(v));
        }
        if let Some(v) = s.get("edge_smoothness") {
            tree.set_edge_smoothness(id, vec2(v));
        }
        if let Some(v) = str_of(s, "texture") {
            let t = ctx.textures.get(v).unwrap_or_else(|| panic!("texture {v} is missing in .assets/lazer"));
            tree.set_texture(id, Some(t));
        }
    }
    if kind == Kind::Text {
        configure_text(tree, id, s);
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
        if let Some(v) = s.get("masking_smoothness") {
            tree.set_masking_smoothness(id, num(v));
        }
        if let Some(e) = s.get("edge_effect") {
            tree.set_edge_effect(
                id,
                EdgeEffect {
                    kind: match str_of(e, "type").expect("edge effect type") {
                        "Shadow" => EdgeEffectType::Shadow,
                        "Glow" => EdgeEffectType::Glow,
                        other => panic!("unknown edge effect {other}"),
                    },
                    radius: num(&e["radius"]),
                    roundness: e.get("roundness").map(num).unwrap_or(0.0),
                    offset: e.get("offset").map(vec2).unwrap_or(Vec2::ZERO),
                    colour: e.get("colour").map(c4).unwrap_or(Color4::BLACK),
                    hollow: e.get("hollow").and_then(|h| h.as_bool()).unwrap_or(false),
                },
            );
        }
        if let Some(v) = str_of(s, "auto_size_axes") {
            match text_flow {
                Some(f) => tree.set_text_flow_auto_size_axes(f, Axes::parse(v)),
                None => tree.set_auto_size_axes(id, Axes::parse(v)),
            }
        }
        if let Some(v) = s.get("auto_size_duration") {
            tree.set_auto_size_duration(id, num(v));
            if let Some(e) = str_of(s, "auto_size_easing") {
                tree.set_auto_size_easing(id, Easing::parse(e));
            }
        }
        if let Some(f) = text_flow {
            if let Some(v) = str_of(s, "text_anchor") {
                tree.set_text_anchor(f, Anchor::parse(v));
            }
            // the defaults are the framework's (`TextFlowState::default`)
            let get = |k: &str, d: f32| s.get(k).map(num).unwrap_or(d);
            tree.set_text_flow_spacing(f, get("line_spacing", 0.0), get("paragraph_spacing", 0.5), get("first_line_indent", 0.0), get("content_indent", 0.0));
            for part in s.get("parts").and_then(|p| p.as_array()).into_iter().flatten() {
                if part.get("new_line").is_some() {
                    tree.text_flow_new_line(f, false);
                } else if part.get("new_paragraph").is_some() {
                    tree.text_flow_new_line(f, true);
                } else {
                    tree.text_flow_add_text(f, "SpriteText", str_of(part, "text").expect("part text"), &mut |tree, node| configure_text(tree, node, part));
                }
            }
        }
        if kind == Kind::Grid {
            let dims = |k: &str| -> Vec<Dimension> { s.get(k).and_then(|d| d.as_array()).map(|a| a.iter().map(dimension).collect()).unwrap_or_default() };
            let (rows, columns) = (dims("rows"), dims("columns"));
            // the cells go in row-major order, as the framework's `layoutContent` adds them
            for (r, row) in s.get("content").and_then(|c| c.as_array()).into_iter().flatten().enumerate() {
                for (c, cell) in row.as_array().expect("content row").iter().enumerate() {
                    if !cell.is_null() {
                        let content = tree.add_grid_cell(id, r, c, kind_of(cell));
                        build_in(tree, Place::Slot(content), cell, rewind, ctx);
                    }
                }
            }
            tree.set_grid_dimensions(id, &rows, &columns);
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
                build(tree, Some(id), k, rewind, ctx);
            }
        }
        // a `[BackgroundDependencyLoader]` method adds its children while the drawable is loading: it is loaded (children are loaded as
        // they are added, alive only after the next life check of this node)
        if let Some(script) = s.get("load_script") {
            tree.load_now(id);
            for k in script["children"].as_array().expect("load_script children") {
                build(tree, Some(id), k, rewind, ctx);
            }
        }
    }
    ctx.list.push((id, s.clone()));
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
        "ShearTo" => Op::ShearTo { shear: vec2(value()), duration, easing },
        "PaddingTo" => Op::PaddingTo { padding: margin(value()), duration, easing },
        "MarginTo" => Op::MarginTo { margin: margin(value()), duration, easing },
        "SpacingTo" => Op::SpacingTo { spacing: vec2(value()), duration, easing },
        "BorderThicknessTo" => Op::BorderThicknessTo { thickness: num(value()), duration, easing },
        "FadeEdgeEffectTo" => Op::FadeEdgeEffectTo { alpha: num(value()), duration, easing },
        "FadeEdgeEffectColourTo" => Op::FadeEdgeEffectColourTo { colour: c4(value()), duration, easing },
        "TweenEdgeEffectTo" => {
            let e = value();
            let effect = EdgeEffect {
                kind: match str_of(e, "type").expect("edge effect type") {
                    "Shadow" => EdgeEffectType::Shadow,
                    "Glow" => EdgeEffectType::Glow,
                    other => panic!("unknown edge effect {other}"),
                },
                radius: num(&e["radius"]),
                roundness: e.get("roundness").map(num).unwrap_or(0.0),
                offset: e.get("offset").map(vec2).unwrap_or(Vec2::ZERO),
                colour: e.get("colour").map(c4).unwrap_or(Color4::BLACK),
                hollow: e.get("hollow").and_then(|h| h.as_bool()).unwrap_or(false),
            };
            Op::TweenEdgeEffectTo { effect, duration, easing }
        }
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

/// The oracle's subclasses of Container / Box that exist only to host the fixture (rewinding root, input root, probes).
fn our_type(golden_type: &str) -> &str {
    match golden_type {
        "RewindContainer" | "ScriptInputManager" | "ProbeContainer" | "ProbeBindingContainer" | "HitContainer" | "FixturePool" | "FixturePoolable" | "AutoSizeContainer" | "LoadScriptContainer" => "Container",
        "AutoSizeFlow" => "FillFlowContainer",
        "ProbeBox" => "Box",
        other => other,
    }
}

/// Deep comparison: numbers within `tol`, strings / bools exact, objects by key, arrays by position.
fn json_close(out: &mut Vec<String>, what: &str, ours: &Json, golden: &Json, tol: f32) {
    match (ours, golden) {
        (Json::Number(_), Json::Number(_)) => {
            if !close(num(ours), num(golden), tol) {
                out.push(format!("{what}: ours {ours} golden {golden}"));
            }
        }
        (Json::Array(a), Json::Array(b)) => {
            if a.len() != b.len() {
                out.push(format!("{what}: ours {ours} golden {golden}"));
                return;
            }
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                json_close(out, &format!("{what}[{i}]"), x, y, tol);
            }
        }
        (Json::Object(a), Json::Object(b)) => {
            for (k, v) in a {
                match b.get(k) {
                    Some(g) => json_close(out, &format!("{what}.{k}"), v, g, tol),
                    None => out.push(format!("{what}.{k}: ours {v} golden missing")),
                }
            }
            for (k, g) in b {
                if !a.contains_key(k) {
                    out.push(format!("{what}.{k}: ours missing golden {g}"));
                }
            }
        }
        _ => {
            if ours != golden {
                out.push(format!("{what}: ours {ours} golden {golden}"));
            }
        }
    }
}

fn compare_node(out: &mut Vec<String>, ours: &Json, golden: &Json, check_load_state: bool) {
    let (Some(o), Some(g)) = (ours.as_object(), golden.as_object()) else {
        out.push(format!("node is not an object: ours {ours} golden {golden}"));
        return;
    };
    for (k, gv) in g {
        // the framework's LoadState is compared where the spec asks for it (the lifecycle fixtures)
        if k == "load_state" && !check_load_state {
            continue;
        }
        match o.get(k) {
            None => out.push(format!("{k}: ours missing golden {gv}")),
            Some(ov) if k == "type" => {
                if ov.as_str() != gv.as_str().map(our_type) {
                    out.push(format!("type: ours {ov} golden {gv}"));
                }
            }
            Some(ov) if k == "z" => compare_floats(out, "z", ov, gv, 0.0),
            Some(ov) if k == "draw_colour" => compare_colour(out, "draw_colour", ov, gv),
            Some(ov) => json_close(out, k, ov, gv, TOL_PX),
        }
    }
    for k in o.keys() {
        if !g.contains_key(k) {
            out.push(format!("{k}: ours {} golden missing", o[k]));
        }
    }
}

fn preorder(tree: &Tree, id: NodeId, out: &mut Vec<NodeId>) {
    out.push(id);
    for c in &tree.node(id).children {
        preorder(tree, *c, out);
    }
}

fn lazer_assets() -> PathBuf {
    root_dir().join("../../.assets/lazer")
}

/// The trace entry as the oracle writes it: `{"kind","target","event","handled", details...}`.
fn trace_json(t: &TraceEvent) -> Json {
    let mut s = format!("{{\"kind\":{},\"target\":{},\"event\":{},\"handled\":{}", Json::String(t.kind.clone()), Json::String(t.target.clone()), Json::String(t.event.clone()), t.handled);
    for (k, v) in &t.details {
        s.push_str(&format!(",\"{k}\":{v}"));
    }
    s.push('}');
    serde_json::from_str(&s).unwrap_or_else(|e| panic!("bad trace {s}: {e}"))
}

fn input_of(op: &Json) -> Input {
    let button = || MouseButton::parse(str_of(op, "button").expect("button"));
    match str_of(op, "op").expect("op") {
        "move" => Input::MouseMove(vec2(&op["pos"])),
        "down" => Input::MouseButton(button(), true),
        "up" => Input::MouseButton(button(), false),
        "key_down" => Input::Key(Key::parse(str_of(op, "key").expect("key")), true),
        "key_up" => Input::Key(Key::parse(str_of(op, "key").expect("key")), false),
        "scroll" => Input::Scroll { delta: vec2(&op["delta"]), precise: op.get("precise").and_then(|p| p.as_bool()).unwrap_or(false) },
        other => panic!("unknown input op {other}"),
    }
}

fn key_binding_set(k: &Json) -> KeyBindingSet {
    let bindings = k["bindings"]
        .as_array()
        .expect("bindings")
        .iter()
        .map(|b| {
            let keys: Vec<InputKey> = b["keys"].as_array().expect("keys").iter().map(|x| InputKey::parse(x.as_str().expect("key name"))).collect();
            KeyBinding::new(&keys, b["action"].as_u64().expect("action") as u32)
        })
        .collect();
    let simultaneous = match str_of(k, "simultaneous").unwrap_or("None") {
        "None" => SimultaneousBindingMode::None,
        "Unique" => SimultaneousBindingMode::Unique,
        "All" => SimultaneousBindingMode::All,
        other => panic!("unknown simultaneous mode {other}"),
    };
    let matching = match str_of(k, "matching").unwrap_or("Any") {
        "Any" => KeyCombinationMatchingMode::Any,
        "Exact" => KeyCombinationMatchingMode::Exact,
        "Modifiers" => KeyCombinationMatchingMode::Modifiers,
        other => panic!("unknown matching mode {other}"),
    };
    let mut set = KeyBindingSet::new(bindings, simultaneous, matching);
    set.handle_repeats = k.get("handle_repeats").and_then(|h| h.as_bool()).unwrap_or(true);
    set.prioritised = k.get("prioritised").and_then(|h| h.as_bool()).unwrap_or(false);
    set
}

/// Gives the drawables of the spec their probe behaviour: input properties plus a handler that answers `true` for the events it handles.
fn attach_probes(tree: &mut Tree, manager: &mut InputManager, list: &[(NodeId, Json)]) {
    for (id, s) in list {
        if let Some(k) = s.get("key_bindings") {
            tree.set_key_bindings(*id, Some(key_binding_set(k)));
        }
        let Some(p) = s.get("probe") else { continue };
        let flag = |name: &str, default: bool| p.get(name).and_then(|v| v.as_bool()).unwrap_or(default);
        tree.set_input(
            *id,
            InputProps {
                handle_positional_input: flag("positional", true),
                handle_non_positional_input: flag("non_positional", true),
                key_binding_handler: flag("key_binding_handler", false),
                requests_focus: flag("requests_focus", false),
                accepts_focus: flag("accepts_focus", false),
                change_focus_on_click: flag("change_focus_on_click", true),
                drag_blocks_click: flag("drag_blocks_click", true),
                ..InputProps::DEFAULT
            },
        );
        let handles: HashSet<String> = p.get("handles").and_then(|h| h.as_array()).map(|a| a.iter().map(|x| x.as_str().expect("event name").to_string()).collect()).unwrap_or_default();
        manager.set_handler(*id, Box::new(move |_, _, ev| handles.contains(ev.kind.name())));
    }
}

fn name_json(tree: &Tree, n: Option<NodeId>) -> Json {
    match n {
        Some(n) => Json::String(tree.node(n).name.clone()),
        None => Json::Null,
    }
}

/// What `run_fixture` needs to find nodes by name: the spec's names, then the handles `pool_get` gave.
fn find(names: &HashMap<String, NodeId>, name: &str) -> NodeId {
    *names.get(name).unwrap_or_else(|| panic!("no node named {name}"))
}

fn run_ops(tree: &mut Tree, ctx: &mut Ctx, names: &mut HashMap<String, NodeId>, ops: &Json) {
    for op in ops.as_array().expect("ops list") {
        match str_of(op, "op").expect("op") {
            // new drawables added to a loaded parent
            "add" => {
                let parent = find(names, str_of(op, "parent").expect("parent"));
                for k in op["children"].as_array().expect("children") {
                    let before = ctx.list.len();
                    build(tree, Some(parent), k, false, ctx);
                    for (id, s) in &ctx.list[before..] {
                        if let Some(n) = str_of(s, "name") {
                            names.entry(n.to_string()).or_insert(*id);
                        }
                    }
                }
            }
            "detach" => tree.detach(find(names, str_of(op, "node").expect("node"))),
            "attach" => tree.attach(find(names, str_of(op, "parent").expect("parent")), find(names, str_of(op, "node").expect("node"))),
            "pool_get" => {
                let pool = ctx.pools[str_of(op, "pool").expect("pool")];
                let setup = op.get("setup").cloned();
                let id = tree.pool_get(pool, |tree, id| {
                    if let Some(s) = &setup {
                        apply_props(tree, id, s);
                    }
                });
                names.insert(str_of(op, "as").expect("as").to_string(), id);
                if let Some(p) = str_of(op, "parent") {
                    tree.attach(find(names, p), id);
                }
            }
            "return" => tree.pool_return(find(names, str_of(op, "node").expect("node"))),
            "set" => apply_props(tree, find(names, str_of(op, "node").expect("node")), op),
            other => panic!("unknown op {other}"),
        }
    }
}

fn run_fixture(spec: &Json, reference: bool) -> Vec<Json> {
    let rewind = spec.get("rewind").and_then(|r| r.as_bool()).unwrap_or(false);
    let input = spec.get("input").and_then(|r| r.as_bool()).unwrap_or(false);
    let mut tree = Tree::new();
    tree.set_reference_mode(reference);
    // the headless host's window (FrameworkSetting.WindowedSize): what `Game.ChildMaskingBounds` is
    tree.set_screen_bounds(Some(RectF::new(0.0, 0.0, 1366.0, 768.0)));
    if let Some(f) = common::fonts() {
        tree.set_fonts(f);
    }
    let mut ctx = new_ctx();
    build(&mut tree, None, &spec["tree"], rewind, &mut ctx);
    let list = std::mem::take(&mut ctx.list);
    let mut names: HashMap<String, NodeId> = HashMap::new();
    for (id, s) in &list {
        if let Some(n) = str_of(s, "name") {
            names.entry(n.to_string()).or_insert(*id);
        }
    }
    // `ReceivePositionalInputAt` overrides, once every name exists
    for (id, s) in &list {
        if str_of(s, "type") != Some("HitContainer") {
            continue;
        }
        let h = &s["hit"];
        let target = str_of(h, "target").map(|t| find(&names, t));
        let hit_test = match str_of(h, "mode").expect("hit mode") {
            "inflate" => HitTest::Inflated { target, margin: h.get("margin").map(margin).unwrap_or(MarginPadding::ZERO) },
            "delegate" => HitTest::Delegate(target.expect("delegate target")),
            other => panic!("unknown hit mode {other}"),
        };
        tree.set_hit_test(*id, hit_test);
    }
    for (id, s) in &list {
        if let Some(t) = s.get("transforms") {
            apply_transforms(&mut tree, *id, t);
        }
    }
    // the oracle's tree has been through a frame at time 0 before it adds children late and runs the scripted structure changes
    let preload = spec.get("preload").and_then(|p| p.as_bool()).unwrap_or(false);
    if preload {
        tree.set_clock_time(ClockId(0), 0.0);
        tree.update();
        for l in spec.get("late").and_then(|l| l.as_array()).into_iter().flatten() {
            let parent = find(&names, str_of(l, "parent").expect("late parent"));
            for k in l["children"].as_array().expect("late children") {
                let before = ctx.list.len();
                let id = build(&mut tree, Some(parent), k, false, &mut ctx);
                if let Some(n) = str_of(k, "name") {
                    names.insert(n.to_string(), id);
                }
                for (nid, ns) in &ctx.list[before..] {
                    if let Some(n) = str_of(ns, "name") {
                        names.entry(n.to_string()).or_insert(*nid);
                    }
                }
            }
        }
    }
    let ops: Vec<Json> = spec.get("ops").and_then(|o| o.as_array()).cloned().unwrap_or_default();

    let mut manager = InputManager::new();
    let trace: Rc<RefCell<Vec<Json>>> = Rc::new(RefCell::new(Vec::new()));
    if input {
        attach_probes(&mut tree, &mut manager, &list);
        let sink = trace.clone();
        manager.set_sink(move |t| {
            if t.kind == "event" {
                sink.borrow_mut().push(trace_json(t));
            }
        });
        // the oracle's tree has been through some frames at time 0 before the first sample
        tree.set_clock_time(ClockId(0), 0.0);
        tree.update();
    }
    let inputs: Vec<&Json> = spec.get("inputs").and_then(|i| i.as_array()).map(|a| a.iter().collect()).unwrap_or_default();

    let mut result = Vec::new();
    for (si, t) in spec["samples"].as_array().expect("samples").iter().enumerate() {
        let time = t.as_f64().expect("number");
        tree.set_clock_time(ClockId(0), time);
        if let Some(o) = ops.get(si) {
            run_ops(&mut tree, &mut ctx, &mut names, o);
        }
        // the oracle dumps while the frame updates: `IsMaskedAway` is the last frame's masking pass, which is what the tree has now
        let flags_before: HashMap<NodeId, bool> = {
            let mut order = Vec::new();
            preorder(&tree, tree.root(), &mut order);
            order.iter().map(|id| (*id, tree.is_masked_away(*id))).collect()
        };
        if input {
            let ins: Vec<Input> = inputs.get(si).map(|l| l.as_array().expect("input list").iter().map(input_of).collect()).unwrap_or_default();
            manager.update(&mut tree, time, &ins);
        }
        tree.update();
        if !reference {
            common::assert_caches_and_emit(&tree, &format!("{} t={time}", spec["name"].as_str().unwrap_or("?")));
        }
        // the oracle's dump reads every drawable
        tree.read_all();
        let mut lines = Vec::new();
        dump::dump_cached(&tree, tree.root(), &mut lines);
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
        if spec.get("masked").and_then(|m| m.as_bool()).unwrap_or(false) {
            // the oracle dumps while the frame updates: `IsMaskedAway` is the last frame's masking pass; ours is read before the frame
            let mut order = Vec::new();
            preorder(&tree, tree.root(), &mut order);
            sample["masked"] = Json::Array(order.iter().map(|id| if tree.node(*id).kind.is_composite() { Json::Bool(flags_before.get(id).copied().unwrap_or(false)) } else { Json::Null }).collect());
        }
        if input {
            sample["events"] = Json::Array(std::mem::take(&mut *trace.borrow_mut()));
            let hovered: Vec<Json> = manager.hovered().iter().map(|h| name_json(&tree, Some(*h))).collect();
            sample["state"] = serde_json::json!({ "focused": name_json(&tree, manager.focused()), "hovered": hovered, "dragged": name_json(&tree, manager.dragged()) });
        }
        result.push(sample);
    }
    result
}

/// The spec files and their goldens (made by `lazer-oracle framework-fixtures <spec> -o <golden>`). The lifecycle file also compares `load_state`.
const FILES: [(&str, &str, bool); 3] = [("framework.json", "framework.json", false), ("framework_lifecycle.json", "framework_lifecycle.json", true), ("framework_alive.json", "framework_alive.json", true)];

fn compare_file(spec_file: &str, golden_file: &str, check_load_state: bool) {
    let spec_path = root_dir().join("tests/fixtures").join(spec_file);
    let golden_path = root_dir().join("../../reference/golden/ui-framework").join(golden_file);
    if !golden_path.exists() {
        eprintln!("SKIPPED framework_fixtures_match_oracle ({spec_file}): {} is missing. Make it with: lazer-oracle framework-fixtures crates/osu-ui/tests/fixtures/{spec_file} -o reference/golden/ui-framework/{golden_file}", golden_path.display());
        return;
    }
    let spec: Json = serde_json::from_str(&std::fs::read_to_string(&spec_path).expect("read spec")).expect("parse spec");
    let golden: Json = serde_json::from_str(&std::fs::read_to_string(&golden_path).expect("read golden")).expect("parse golden");
    let specs = spec["fixtures"].as_array().expect("fixtures");
    let goldens = golden["fixtures"].as_array().expect("golden fixtures");
    assert_eq!(specs.len(), goldens.len(), "{golden_file}: the golden file was made from another spec: re-run the oracle");

    let only = std::env::var("OSU_UI_FIXTURE").ok();
    let mut report = Vec::new();
    let mut compared = 0usize;
    let mut event_checks = 0usize;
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
        for (si, (o, gs)) in ours.iter().zip(gold).enumerate() {
            let time = o["time"].as_f64().unwrap_or(f64::NAN);
            let (on, gn) = (o["nodes"].as_array().expect("nodes"), gs["nodes"].as_array().expect("nodes"));
            if on.len() != gn.len() {
                fixture_errors.push(format!("t={time}: node count ours {} golden {}", on.len(), gn.len()));
                continue;
            }
            if o.get("hits") != gs.get("hits") {
                fixture_errors.push(format!("t={time}: positional hits ours {} golden {}", o.get("hits").unwrap_or(&Json::Null), gs.get("hits").unwrap_or(&Json::Null)));
            }
            if gs.get("masked").is_some() && si > 0 && gs.get("masked") != o.get("masked") {
                fixture_errors.push(format!("t={time}: IsMaskedAway (pre-order, composites) ours {} golden {}", o.get("masked").unwrap_or(&Json::Null), gs["masked"]));
            }
            for key in ["events", "state"] {
                if gs.get(key).is_some() || o.get(key).is_some() {
                    let mut errs = Vec::new();
                    json_close(&mut errs, key, o.get(key).unwrap_or(&Json::Null), gs.get(key).unwrap_or(&Json::Null), TOL_PX);
                    event_checks += gs.get(key).and_then(|v| v.as_array()).map_or(0, |a| a.len());
                    for e in errs {
                        fixture_errors.push(format!("t={time} {e}"));
                    }
                }
            }
            for (a, b) in on.iter().zip(gn) {
                compared += 1;
                let mut errs = Vec::new();
                compare_node(&mut errs, a, b, check_load_state);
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
    assert!(report.is_empty(), "{} of {} fixtures of {spec_file} differ from the oracle ({} nodes compared):\n{}", report.len(), specs.len(), compared, report.join("\n"));
    eprintln!("{spec_file}: {} fixtures, {} node snapshots and {} input events match the oracle", specs.len(), compared, event_checks);
}

#[test]
fn framework_fixtures_match_oracle() {
    let (spec, golden, load_state) = FILES[0];
    compare_file(spec, golden, load_state);
}

/// Detach and re-attach, pools, `ReceivePositionalInputAt` overrides, edge effect transforms and the load state, with `load_state`
/// compared as well.
#[test]
fn lifecycle_fixtures_match_oracle() {
    let (spec, golden, load_state) = FILES[1];
    compare_file(spec, golden, load_state);
}

/// `BorderThickness` as a transform member, `AutoSizeDuration` / `AutoSizeEasing`, `IsMaskedAway` (its flag and what it skips) and children
/// added while their parent loads, with `load_state` compared as well.
#[test]
fn alive_fixtures_match_oracle() {
    let (spec, golden, load_state) = FILES[2];
    compare_file(spec, golden, load_state);
}

/// The fast tree (caches, work lists, invalidation) gives exactly the same snapshots as reference mode (everything every frame).
#[test]
fn fixtures_are_identical_in_reference_mode() {
    for (file, _, _) in FILES {
        let spec_path = root_dir().join("tests/fixtures").join(file);
        let spec: Json = serde_json::from_str(&std::fs::read_to_string(&spec_path).expect("read spec")).expect("parse spec");
        for s in spec["fixtures"].as_array().expect("fixtures") {
            let (fast, reference) = (run_fixture(s, false), run_fixture(s, true));
            assert_eq!(fast, reference, "fixture {}: fast and reference mode differ", s["name"]);
        }
    }
}
