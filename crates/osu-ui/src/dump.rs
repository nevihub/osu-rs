//! Debug dump of the tree in the oracle's `ui-tree` line shape (tools/lazer-oracle/UiTreeDump.cs): one JSON object per
//! drawable, pre-order, children by Depth then insertion. Only the fields the framework tests compare are written
//! (path, type, name, present, alpha, quad, draw_size, draw_colour, text, ...); same names and units as the oracle.

use crate::colour::{ColourInfo, DrawColourInfo};
use crate::math::*;
use crate::node::*;
use crate::tree::Tree;
use std::fmt::Write;

/// What a dump says about a drawable's load state and `IsAlive`, for hosts that model the framework's loading (`LoadState`,
/// `CompositeDrawable.updateChildrenLife`): the tree itself treats every node as loaded.
pub type StateFn<'a> = &'a dyn Fn(NodeId) -> (&'static str, bool);

/// Appends one JSON line per drawable under `root` to `lines`.
pub fn dump(tree: &Tree, root: NodeId, lines: &mut Vec<String>) {
    let state = |id: NodeId| (tree.node(id).load_state.name(), tree.node(id).is_alive);
    walk(tree, root, "0".to_string(), 0, &DrawInfo::IDENTITY, &DrawColourInfo::ROOT, &state, false, lines);
}

/// Like `dump`, but a node whose cached `DrawInfo` / `DrawColourInfo` is valid says the cached value, which is what the framework
/// answers when read (`Tree::read_all` first). Use it to compare with oracle output; `dump` always computes fresh.
pub fn dump_cached(tree: &Tree, root: NodeId, lines: &mut Vec<String>) {
    let state = |id: NodeId| (tree.node(id).load_state.name(), tree.node(id).is_alive);
    walk(tree, root, "0".to_string(), 0, &DrawInfo::IDENTITY, &DrawColourInfo::ROOT, &state, true, lines);
}

/// The load state of the framework's loading as far as `LoadComplete` goes: a node that was never alive, or sits under one that was
/// never alive, has been loaded (`Ready`) but no `UpdateSubTree` has reached it, so it says `Ready`; any other node `Loaded`.
pub fn lifetime_state(tree: &Tree, id: NodeId) -> (&'static str, bool) {
    let mut at = Some(id);
    let mut loaded = true;
    while let Some(n) = at {
        let node = tree.node(n);
        if !node.ever_alive {
            loaded = false;
            break;
        }
        at = node.parent;
    }
    (if loaded { "Loaded" } else { "Ready" }, tree.node(id).is_alive)
}

/// Like `dump`, for the subtree of an inner node: the path of `root` is `0`, its geometry and colour come from its real ancestors.
/// `state` gives each node's `load_state` and `alive`.
pub fn dump_node(tree: &Tree, root: NodeId, state: StateFn, lines: &mut Vec<String>) {
    let (di, ci) = match tree.node(root).parent {
        Some(p) => (tree.draw_info(p), tree.draw_colour_info(p)),
        None => (DrawInfo::IDENTITY, DrawColourInfo::ROOT),
    };
    walk(tree, root, "0".to_string(), 0, &di, &ci, state, false, lines);
}

/// `dump_node` of what a `Tree::read_all` left cached (`dump_cached` for the subtree of an inner node): the geometry and colours of the
/// nodes the update never reached are what they were when last read. Call `read_all` first.
pub fn dump_node_cached(tree: &Tree, root: NodeId, state: StateFn, lines: &mut Vec<String>) {
    let (di, ci) = match tree.node(root).parent {
        Some(p) => {
            let dc = tree.draw_cache[p.0 as usize];
            (dc.di, dc.ci)
        }
        None => (DrawInfo::IDENTITY, DrawColourInfo::ROOT),
    };
    walk(tree, root, "0".to_string(), 0, &di, &ci, state, true, lines);
}

#[allow(clippy::too_many_arguments)]
fn walk(tree: &Tree, id: NodeId, path: String, depth: usize, parent_di: &DrawInfo, parent_ci: &DrawColourInfo, state: StateFn, cached: bool, lines: &mut Vec<String>) {
    let n = tree.node(id);
    let inv = tree.hot[id.0 as usize].inv;
    let dc = tree.draw_cache[id.0 as usize];
    // what the tree has cached is what the framework would answer (see `Tree::read_all`); a node whose cache is stale computes it
    let di = if cached && inv & crate::cache::INV_DI == 0 { dc.di } else { tree.child_draw_info(id, parent_di) };
    let ci = if cached && inv & crate::cache::INV_CI == 0 { dc.ci } else { tree.child_draw_colour_info(id, parent_ci, parent_di, &di) };
    let mut s = String::with_capacity(512);
    node_json(tree, id, &path, depth, &di, &ci, state(id), &mut s);
    lines.push(s);
    for (i, c) in n.children.iter().enumerate() {
        walk(tree, *c, format!("{path}.{i}"), depth + 1, &di, &ci, state, cached, lines);
    }
}

fn fv(s: &mut String, v: f32) {
    if v.is_finite() {
        // the exact value of the float, as the oracle writes it (widened to double)
        let _ = write!(s, "{}", v as f64);
    } else if v.is_nan() {
        s.push_str("\"nan\"");
    } else if v > 0.0 {
        s.push_str("\"inf\"");
    } else {
        s.push_str("\"-inf\"");
    }
}

fn vec(s: &mut String, name: &str, v: Vec2) {
    let _ = write!(s, ",\"{name}\":[");
    fv(s, v.x);
    s.push(',');
    fv(s, v.y);
    s.push(']');
}

fn srgb(s: &mut String, c: crate::colour::Color4) {
    s.push('[');
    fv(s, c.r);
    s.push(',');
    fv(s, c.g);
    s.push(',');
    fv(s, c.b);
    s.push(',');
    fv(s, c.a);
    s.push(']');
}

fn colour(s: &mut String, c: &ColourInfo) {
    if c.has_single_colour {
        srgb(s, c.tl.0);
    } else {
        s.push_str("{\"tl\":");
        srgb(s, c.tl.0);
        s.push_str(",\"tr\":");
        srgb(s, c.tr.0);
        s.push_str(",\"bl\":");
        srgb(s, c.bl.0);
        s.push_str(",\"br\":");
        srgb(s, c.br.0);
        s.push('}');
    }
}

fn json_str(s: &mut String, v: &str) {
    s.push('"');
    for ch in v.chars() {
        match ch {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(s, "\\u{:04x}", c as u32);
            }
            c => s.push(c),
        }
    }
    s.push('"');
}

#[allow(clippy::too_many_arguments)]
fn node_json(tree: &Tree, id: NodeId, path: &str, depth: usize, di: &DrawInfo, ci: &DrawColourInfo, state: (&'static str, bool), s: &mut String) {
    let n = tree.node(id);
    let _ = write!(s, "{{\"path\":\"{path}\",\"depth\":{depth},\"type\":\"{}\"", n.type_name.unwrap_or(n.kind.type_name()));
    if !n.name.is_empty() {
        s.push_str(",\"name\":");
        json_str(s, &n.name);
    }
    let _ = write!(s, ",\"load_state\":\"{}\",\"present\":{},\"alive\":{}", state.0, n.is_present(), state.1);
    if n.always_present {
        s.push_str(",\"always_present\":true");
    }
    s.push_str(",\"alpha\":");
    fv(s, n.alpha);
    s.push_str(",\"z\":");
    fv(s, n.depth);

    let q = tree.screen_space_draw_quad_with(id, di);
    s.push_str(",\"quad\":[");
    for (i, p) in [q.tl, q.tr, q.br, q.bl].iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        fv(s, p.x);
        s.push(',');
        fv(s, p.y);
    }
    s.push(']');
    vec(s, "draw_size", tree.draw_size(id));

    if n.scale != Vec2::ONE {
        vec(s, "scale", n.scale);
    }
    if n.rotation != 0.0 {
        s.push_str(",\"rotation\":");
        fv(s, n.rotation);
    }
    if n.shear != Vec2::ZERO {
        vec(s, "shear", n.shear);
    }
    vec(s, "position", n.position);
    vec(s, "size", n.size);
    let _ = write!(s, ",\"anchor\":\"{}\",\"origin\":\"{}\"", n.anchor.name(), n.origin.name());
    if n.relative_size_axes != Axes::NONE {
        let _ = write!(s, ",\"relative_size_axes\":\"{}\"", n.relative_size_axes.name());
    }
    if n.relative_position_axes != Axes::NONE {
        let _ = write!(s, ",\"relative_position_axes\":\"{}\"", n.relative_position_axes.name());
    }
    if n.fill_mode != FillMode::Stretch {
        let _ = write!(s, ",\"fill_mode\":\"{}\"", n.fill_mode.name());
    }
    s.push_str(",\"draw_colour\":");
    if n.kind == Kind::Path {
        // framework: a `Path` is drawn into a frame buffer with the real colour applied when the buffer is drawn; its own
        // `DrawColourInfo` is white (PROVEN by the oracle's `DrawableSliderPath` nodes)
        colour(s, &crate::colour::ColourInfo::WHITE);
    } else {
        colour(s, &ci.colour);
    }
    if !n.colour.has_single_colour || n.colour.tl.0 != crate::colour::Color4::WHITE {
        s.push_str(",\"colour\":");
        colour(s, &n.colour);
    }
    let _ = write!(s, ",\"blending\":\"{}/{}/{}\"", ci.blending.source.name(), ci.blending.destination.name(), ci.blending.rgb_equation.name());

    if n.kind.is_composite() {
        if n.masking {
            s.push_str(",\"masking\":true,\"corner_radius\":");
            fv(s, n.corner_radius);
            if n.corner_exponent != 2.0 {
                s.push_str(",\"corner_exponent\":");
                fv(s, n.corner_exponent);
            }
            if n.masking_smoothness != 1.0 {
                s.push_str(",\"masking_smoothness\":");
                fv(s, n.masking_smoothness);
            }
            if n.border_thickness > 0.0 {
                s.push_str(",\"border_thickness\":");
                fv(s, n.border_thickness);
                s.push_str(",\"border_colour\":");
                colour(s, &n.border_colour);
            }
        }
        if n.edge_effect.kind != EdgeEffectType::None {
            let e = &n.edge_effect;
            let _ = write!(s, ",\"edge_effect\":{{\"type\":\"{}\",\"radius\":", if e.kind == EdgeEffectType::Shadow { "Shadow" } else { "Glow" });
            fv(s, e.radius);
            s.push_str(",\"roundness\":");
            fv(s, e.roundness);
            vec(s, "offset", e.offset);
            s.push_str(",\"colour\":");
            srgb(s, e.colour);
            let _ = write!(s, ",\"hollow\":{}}}", e.hollow);
        }
        if let Some(b) = &n.buffered {
            s.push_str(",\"buffered\":{\"blur_sigma\":[");
            fv(s, b.blur_sigma.x);
            s.push(',');
            fv(s, b.blur_sigma.y);
            s.push_str("],\"grayscale\":");
            fv(s, b.grayscale);
            s.push('}');
        }
        if n.padding != MarginPadding::ZERO {
            s.push_str(",\"padding\":[");
            for (i, v) in [n.padding.top, n.padding.right, n.padding.bottom, n.padding.left].iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                fv(s, *v);
            }
            s.push(']');
        }
    }
    if let Some(t) = n.text.as_deref() {
        s.push_str(",\"text\":");
        json_str(s, &t.text);
        s.push_str(",\"font\":{\"family\":");
        json_str(s, t.font.family.as_deref().unwrap_or(""));
        s.push_str(",\"weight\":");
        json_str(s, t.font.weight.as_deref().unwrap_or(""));
        s.push_str(",\"size\":");
        fv(s, t.font.size);
        if t.font.italics {
            s.push_str(",\"italics\":true");
        }
        if t.font.fixed_width {
            s.push_str(",\"fixed_width\":true");
        }
        s.push('}');
        if t.shadow {
            s.push_str(",\"shadow\":{\"offset\":[");
            fv(s, t.shadow_offset.x);
            s.push(',');
            fv(s, t.shadow_offset.y);
            s.push_str("],\"colour\":");
            srgb(s, t.shadow_colour);
            s.push('}');
        }
        if t.spacing != Vec2::ZERO {
            vec(s, "spacing", t.spacing);
        }
        if t.allow_multiline {
            s.push_str(",\"multiline\":true");
        }
        if t.truncate {
            s.push_str(",\"truncate\":true");
        }
    } else if matches!(n.kind, Kind::Box | Kind::Sprite | Kind::CircularProgress) && n.sprite.as_deref().is_some_and(|sp| sp.icon) {
        // a SpriteIcon is not a Sprite: the oracle writes no texture
    } else if matches!(n.kind, Kind::Box | Kind::Sprite | Kind::CircularProgress)
        || (n.kind == Kind::Quads && n.sprite.is_some())
    {
        let default_state = SpriteState::default();
        let sp = n.sprite.as_deref().unwrap_or(&default_state);
        match (&sp.texture, n.kind) {
            (Some(t), _) => {
                s.push_str(",\"texture\":{\"name\":");
                json_str(s, t.name());
                if !t.store().is_empty() {
                    s.push_str(",\"store\":");
                    json_str(s, t.store());
                }
                let _ = write!(s, ",\"width\":{},\"height\":{},\"scale_adjust\":", t.width(), t.height());
                fv(s, t.scale_adjust());
                s.push('}');
            }
            (None, Kind::Box | Kind::CircularProgress) => s.push_str(",\"texture\":{\"name\":\"\",\"width\":1,\"height\":1,\"scale_adjust\":1}"),
            _ => {}
        }
        let r = crate::emit::draw_texture_rectangle(sp, tree.draw_size(id));
        s.push_str(",\"texture_rect\":[");
        for (i, v) in [r.x, r.y, r.w, r.h].iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            fv(s, *v);
        }
        s.push(']');
    }
    if let Some(p) = n.path.as_deref() {
        s.push_str(",\"path_radius\":");
        fv(s, p.path_radius);
        s.push_str(",\"path_vertices\":[");
        let mut emit_v = |i: usize, v: Vec2| {
            if i > 0 { s.push(','); }
            fv(s, v.x); s.push(','); fv(s, v.y);
        };
        if let (Some((st, lo, hi, en)), Some(full)) = (p.slice, p.full.as_deref()) {
            for (i, v) in std::iter::once(st).chain(full[lo..hi].iter().copied()).chain(std::iter::once(en)).enumerate() {
                emit_v(i, v);
            }
        } else {
            for (i, &v) in p.vertices.iter().enumerate() { emit_v(i, v); }
        }
        s.push(']');
    }
    if let Some(lg) = n.triangles.as_deref().and_then(|t| t.legacy.as_deref()) {
        // the older `Triangles`' particles (the oracle reads its private `parts`): [x, y, scale, shade] each
        s.push_str(",\"triangle_particles\":[");
        for (i, p) in lg.parts.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push('[');
            for (k, v) in [p.position.x, p.position.y, p.scale, p.colour_shade].iter().enumerate() {
                if k > 0 {
                    s.push(',');
                }
                fv(s, *v);
            }
            s.push(']');
        }
        s.push(']');
    }
    if let Some(h) = n.hit_object.as_deref() {
        let _ = write!(
            s,
            ",\"hit_object\":{{\"type\":\"{}\",\"start_time\":{},\"combo_index\":{},\"index_in_combo\":{},\"state\":\"{}\",\"result\":\"{}\"}}",
            h.kind, h.start_time, h.combo_index, h.index_in_combo, h.state, h.result
        );
    }
    s.push('}');
}
