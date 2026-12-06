//! Random trees, random property changes between frames and random transforms, run twice: once normally (invalidation caches,
//! work lists) and once in reference mode (everything recomputed every frame, as before the caches). After every frame the two
//! trees dump identical snapshots (bit for bit), the normal tree's caches equal a computation from scratch, and its cached
//! emit equals the reference emit command for command.

use crate::common;

use osu_ui::*;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, percent: usize) -> bool {
        self.below(100) < percent
    }
    fn f(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (self.next() % 10_000) as f32 / 10_000.0 * (hi - lo)
    }
    fn v2(&mut self, lo: f32, hi: f32) -> Vec2 {
        v2(self.f(lo, hi), self.f(lo, hi))
    }
}

/// What the generator remembers about a node (to keep the operations legal).
#[derive(Clone, Copy)]
struct Info {
    kind: Kind,
    auto: bool,
    /// Inside a flow (no relative axes, default anchors).
    in_flow: bool,
    in_auto: bool,
}

struct Pair {
    fast: Tree,
    refr: Tree,
    infos: Vec<(NodeId, Info)>,
}

impl Pair {
    fn both(&mut self, f: impl Fn(&mut Tree)) {
        f(&mut self.fast);
        f(&mut self.refr);
    }
    fn live(&self) -> Vec<(NodeId, Info)> {
        self.infos.iter().copied().filter(|(id, _)| self.fast.node(*id).parent.is_some() || *id == self.fast.root()).collect()
    }
}

fn colour(rng: &mut Rng) -> ColourInfo {
    let c = |rng: &mut Rng| SrgbColour(Color4::new(rng.f(0.0, 1.0), rng.f(0.0, 1.0), rng.f(0.0, 1.0), rng.f(0.2, 1.0)));
    match rng.below(6) {
        0 => ColourInfo::gradient_horizontal(c(rng), c(rng)),
        1 => ColourInfo::gradient_vertical(c(rng), c(rng)),
        _ => ColourInfo::single(c(rng)),
    }
}

fn add_node(p: &mut Pair, rng: &mut Rng, parent: NodeId, pinfo: Info, depth: usize, with_children: bool) -> NodeId {
    let in_flow = pinfo.kind == Kind::FillFlow;
    let in_auto = pinfo.auto;
    let kind = if depth >= 3 || !with_children {
        if rng.chance(15) { Kind::Text } else { Kind::Box }
    } else {
        match rng.below(10) {
            0..=3 => Kind::Container,
            4..=5 => Kind::FillFlow,
            _ => Kind::Box,
        }
    };
    let auto = kind.is_composite() && rng.chance(35);
    let relative_ok = !in_flow && !in_auto && !kind.is_composite();
    let ids = {
        let (a, b) = (p.fast.add(parent, kind), p.refr.add(parent, kind));
        assert_eq!(a, b, "node ids differ between the trees");
        a
    };
    let size = rng.v2(5.0, 120.0);
    let pos = rng.v2(-30.0, 200.0);
    let col = colour(rng);
    let alpha = if rng.chance(15) { 0.0 } else { rng.f(0.3, 1.0) };
    let relative = relative_ok && rng.chance(20);
    let rel_axes = Axes(1 + rng.below(3) as u8);
    let anchor_ok = !in_flow && !in_auto;
    let anchors = [Anchor::TOP_LEFT, Anchor::CENTRE, Anchor::BOTTOM_RIGHT, Anchor::TOP_CENTRE];
    let anchor = anchors[rng.below(anchors.len())];
    let origin = anchors[rng.below(anchors.len())];
    // (the framework does not update an auto size on an axis a rotated child changed only the other axis of: no rotation under auto sizing parents)
    let rotation = if rng.chance(25) && !in_auto { rng.f(-90.0, 90.0) } else { 0.0 };
    let scale = if rng.chance(20) { rng.v2(0.5, 1.8) } else { Vec2::ONE };
    let name = format!("n{}", ids.0);
    let text = format!("t{}", rng.below(1000));
    let padding = MarginPadding { top: rng.f(0.0, 10.0), left: rng.f(0.0, 10.0), bottom: rng.f(0.0, 10.0), right: rng.f(0.0, 10.0) };
    let spacing = rng.v2(0.0, 6.0);
    let axes_auto = [Axes::X, Axes::Y, Axes::BOTH][rng.below(3)];
    let masking = rng.chance(20);
    let use_padding = kind.is_composite() && rng.chance(30);
    let fill = (kind == Kind::Box && relative && rel_axes == Axes::BOTH && rng.chance(30)).then(|| [FillMode::Fill, FillMode::Fit][rng.below(2)]);
    let rel_pos = relative_ok && rng.chance(10);
    p.both(|t| {
        t.set_name(ids, &name);
        if kind == Kind::Text {
            t.set_text(ids, &text);
        }
        if auto {
            t.set_auto_size_axes(ids, axes_auto);
        } else if relative {
            t.set_relative_size_axes(ids, rel_axes);
            if let Some(f) = fill {
                t.set_fill_mode(ids, f);
            }
        } else {
            t.set_size(ids, size);
        }
        if rel_pos {
            t.set_relative_position_axes(ids, Axes::X);
            t.set_x(ids, 0.25);
        } else {
            t.set_position(ids, pos);
        }
        if anchor_ok {
            t.set_anchor(ids, anchor);
        }
        t.set_origin(ids, origin);
        t.set_rotation(ids, rotation);
        t.set_scale(ids, scale);
        t.set_colour(ids, col);
        t.set_alpha(ids, alpha);
        if kind.is_composite() {
            t.set_masking(ids, masking);
            if use_padding {
                t.set_padding(ids, padding);
            }
        }
        if kind == Kind::FillFlow {
            t.set_spacing(ids, spacing);
        }
    });
    let info = Info { kind, auto, in_flow, in_auto };
    p.infos.retain(|(i, _)| *i != ids);
    p.infos.push((ids, info));
    if kind.is_composite() && with_children {
        let n = 2 + rng.below(6);
        for _ in 0..n {
            add_node(p, rng, ids, info, depth + 1, true);
        }
    }
    ids
}

fn rng_fixed(size: f32) -> bool {
    size > 20.0
}

fn random_op(p: &mut Pair, rng: &mut Rng, time: f64) {
    let live = p.live();
    let (id, info) = live[rng.below(live.len())];
    let is_root = id == p.fast.root();
    let pick = rng.below(30);
    if std::env::var("OSU_UI_FUZZ_LOG").is_ok() {
        eprintln!("  op {pick} on {id:?} {:?} parent {:?}", info.kind, p.fast.node(id).parent);
    }
    match pick {
        0 => {
            let v = rng.v2(-30.0, 200.0);
            if !p.fast.node(id).relative_position_axes.has(Axes::X) && !is_root {
                p.both(|t| t.set_position(id, v));
            }
        }
        1 => {
            let v = rng.f(-30.0, 200.0);
            if p.fast.node(id).relative_position_axes == Axes::NONE && !is_root {
                p.both(|t| t.set_x(id, v));
            }
        }
        2 if !info.auto && !is_root && p.fast.node(id).relative_size_axes == Axes::NONE => {
            let v = rng.v2(5.0, 120.0);
            p.both(|t| t.set_size(id, v));
        }
        3 => {
            let v = [0.0, 0.00005, 0.4, 1.0][rng.below(4)];
            p.both(|t| t.set_alpha(id, v));
        }
        4 => {
            let v = [Vec2::ONE, v2(0.0, 1.0), v2(1.5, 0.7), v2(-1.0, 1.0)][rng.below(4)];
            p.both(|t| t.set_scale(id, v));
        }
        5 if !info.in_auto => {
            let v = rng.f(-180.0, 180.0);
            p.both(|t| t.set_rotation(id, v));
        }
        6 if !info.in_auto => {
            let v = if rng.chance(50) { v2(0.0, 0.0) } else { rng.v2(-0.5, 0.5) };
            p.both(|t| t.set_shear(id, v));
        }
        7 => {
            let c = colour(rng);
            p.both(|t| t.set_colour(id, c));
        }
        8 if info.kind.is_composite() => {
            let v = MarginPadding { top: rng.f(0.0, 12.0), left: rng.f(0.0, 12.0), bottom: rng.f(0.0, 12.0), right: rng.f(0.0, 12.0) };
            p.both(|t| t.set_padding(id, v));
        }
        9 if info.kind == Kind::FillFlow => {
            let v = rng.v2(0.0, 8.0);
            p.both(|t| t.set_spacing(id, v));
        }
        10 if info.in_flow => {
            let v = rng.f(-3.0, 3.0);
            p.both(|t| t.set_layout_position(id, v));
        }
        11 if !is_root => {
            let start = if rng.chance(50) { f64::MIN } else { time + rng.f(-100.0, 400.0) as f64 };
            let end = if rng.chance(50) { f64::MAX } else { time + rng.f(100.0, 900.0) as f64 };
            p.both(|t| t.set_lifetime(id, start, end));
        }
        12 | 13 if info.kind.is_composite() && p.fast.node(id).children.len() < 12 => {
            let parent_info = info;
            let (a, b) = (p.fast.add(id, Kind::Box), p.refr.add(id, Kind::Box));
            assert_eq!(a, b);
            let size = rng.v2(5.0, 60.0);
            let pos = rng.v2(0.0, 100.0);
            p.both(|t| {
                t.set_size(a, size);
                t.set_position(a, pos);
            });
            p.infos.retain(|(i, _)| *i != a);
            p.infos.push((a, Info { kind: Kind::Box, auto: false, in_flow: parent_info.kind == Kind::FillFlow, in_auto: parent_info.auto }));
        }
        14 if !is_root && rng.chance(40) => {
            // remove the node and forget it and everything below it
            p.both(|t| t.remove(id));
        }
        15 => {
            let v = [Anchor::TOP_LEFT, Anchor::CENTRE, Anchor::BOTTOM_RIGHT][rng.below(3)];
            p.both(|t| t.set_origin(id, v));
        }
        16 if !info.in_flow && !info.in_auto && !is_root => {
            let v = [Anchor::TOP_LEFT, Anchor::CENTRE, Anchor::BOTTOM_RIGHT][rng.below(3)];
            p.both(|t| t.set_anchor(id, v));
        }
        17 => {
            let v = MarginPadding { top: rng.f(0.0, 8.0), left: rng.f(0.0, 8.0), bottom: rng.f(0.0, 8.0), right: rng.f(0.0, 8.0) };
            p.both(|t| t.set_margin(id, v));
        }
        18 => {
            let v = rng.chance(50);
            p.both(|t| t.set_always_present(id, v));
        }
        19..=22 if !is_root => {
            // a transform sequence on a member that is legal for this node
            let dur = 50.0 + rng.f(0.0, 600.0) as f64;
            let easing = [Easing::None, Easing::OutQuint, Easing::InOutSine, Easing::OutElastic][rng.below(4)];
            let delay = if rng.chance(30) { rng.f(0.0, 300.0) as f64 } else { 0.0 };
            let looped = rng.chance(30);
            let relpos = p.fast.node(id).relative_position_axes != Axes::NONE;
            let relsize = p.fast.node(id).relative_size_axes != Axes::NONE;
            let mut ops: Vec<Op> = vec![Op::FadeTo { alpha: rng.f(0.0, 1.0), duration: dur, easing }, Op::ScaleTo { scale: rng.v2(0.5, 1.6), duration: dur, easing }];
            if !info.in_auto {
                ops.push(Op::RotateTo { rotation: rng.f(-45.0, 45.0), duration: dur, easing });
            }
            if !info.in_flow && !relpos {
                ops.push(Op::MoveTo { position: rng.v2(0.0, 150.0), duration: dur, easing });
                ops.push(Op::MoveToX { x: rng.f(0.0, 150.0), duration: dur, easing });
            }
            if !info.auto && !relsize {
                ops.push(Op::ResizeTo { size: rng.v2(5.0, 100.0), duration: dur, easing });
            }
            let op = ops[rng.below(ops.len())];
            let op2 = ops[rng.below(ops.len())];
            p.both(|t| {
                let mut s = if delay > 0.0 { t.delay(id, delay) } else { t.apply_op(id, op) };
                if delay > 0.0 {
                    s = t.seq_append_op(s, op);
                }
                s = t.seq_then(s, 0.0);
                s = t.seq_append_op(s, op2);
                if looped {
                    t.seq_loop(s, 20.0);
                }
            });
        }
        23 if !is_root => {
            p.both(|t| t.clear_transforms(id, None));
        }
        24 if !is_root => {
            let v = rng.chance(50);
            p.both(|t| t.set_remove_completed_transforms(id, v));
        }
        25 if info.kind == Kind::Text => {
            let s = format!("w{} quick brown fox", rng.below(100));
            p.both(|t| t.set_text(id, &s));
        }
        26 if info.kind == Kind::Text => {
            let fs = 14.0 + rng.below(3) as f32 * 4.0;
            let w = [FontWeight::Regular, FontWeight::Bold][rng.below(2)];
            p.both(|t| t.set_font(id, OsuFont::get_font(Typeface::Torus, fs, w, false, rng_fixed(fs))));
        }
        27 if info.kind == Kind::Text => {
            let v = rng.chance(50);
            p.both(|t| t.set_shadow(id, v));
        }
        28 if info.kind == Kind::Text => {
            let v = rng.v2(0.0, 4.0);
            p.both(|t| t.set_spacing(id, v));
        }
        29 if info.kind.is_composite() => {
            let (m, r) = (rng.chance(60), rng.f(0.0, 12.0));
            p.both(|t| {
                t.set_masking(id, m);
                t.set_corner_radius(id, r);
            });
        }
        _ => {}
    }
}

fn run(seed: u64, frames: usize) {
    let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let mut p = Pair { fast: Tree::new(), refr: Tree::new(), infos: Vec::new() };
    p.refr.set_reference_mode(true);
    if let (Some(a), Some(b)) = (common::fonts(), common::fonts()) {
        p.fast.set_fonts(a);
        p.refr.set_fonts(b);
    }
    let root = p.fast.root();
    p.both(|t| t.set_size(root, v2(800.0, 600.0)));
    let root_info = Info { kind: Kind::Container, auto: false, in_flow: false, in_auto: false };
    p.infos.push((root, root_info));
    for _ in 0..(3 + rng.below(4)) {
        add_node(&mut p, &mut rng, root, root_info, 0, true);
    }
    let mut time = 0.0f64;
    let mut prev: Vec<String> = Vec::new();
    for frame in 0..frames {
        let what = format!("seed {seed} frame {frame}");
        if std::env::var("OSU_UI_FUZZ_LOG").is_ok() {
            eprintln!("{what}");
        }
        let ops = rng.below(5);
        for _ in 0..ops {
            random_op(&mut p, &mut rng, time);
        }
        // mostly forward in time; sometimes a seek back, sometimes a standstill
        time = match rng.below(20) {
            0 => (time - rng.f(100.0, 800.0) as f64).max(0.0),
            1 => time,
            _ => time + 8.0 + rng.f(0.0, 40.0) as f64,
        };
        p.both(|t| t.set_clock_time(ClockId(0), time));
        p.both(|t| t.update());
        let (mut a, mut b) = (Vec::new(), Vec::new());
        dump::dump(&p.fast, p.fast.root(), &mut a);
        if let Err(e) = p.fast.check_layouts(0.05) {
            let brief = |l: &str| {
                let v: serde_json::Value = serde_json::from_str(l).expect("json");
                format!("{} {} size {} pos {} rot {} scale {} present {}", v["path"], v["name"], v["size"], v["position"], v["rotation"], v["scale"], v["present"])
            };
            let mut msg = format!("{what}: {e}\n");
            for (x, y) in prev.iter().zip(&a) {
                if x != y && std::env::var("OSU_UI_FUZZ_LOG").is_ok() {
                    msg += &format!("  was {}\n  now {}\n", brief(x), brief(y));
                }
            }
            panic!("{msg}");
        }
        prev = a.clone();
        dump::dump(&p.refr, p.refr.root(), &mut b);
        assert_eq!(a.len(), b.len(), "{what}: node count differs");
        let bad: Vec<usize> = (0..a.len()).filter(|&i| !json_close(&serde_json::from_str(&a[i]).expect("json"), &serde_json::from_str(&b[i]).expect("json"))).collect();
        if !bad.is_empty() {
            let brief = |l: &str| {
                let v: serde_json::Value = serde_json::from_str(l).expect("json");
                format!("{} {} size {} pos {}", v["path"], v["name"], v["size"], v["position"])
            };
            let mut msg = format!("{what}: {} dump lines differ:\n", bad.len());
            for i in bad.iter().take(2) {
                msg += &format!("  fast {}\n  ref  {}\n", brief(&a[*i]), brief(&b[*i]));
            }
            if std::env::var("OSU_UI_FUZZ_LOG").is_ok() {
                // is the reference tree still moving when nothing changes?
                for k in 0..4 {
                    p.refr.update();
                    p.fast.update();
                    let (mut ra, mut rb) = (Vec::new(), Vec::new());
                    dump::dump(&p.fast, p.fast.root(), &mut ra);
                    dump::dump(&p.refr, p.refr.root(), &mut rb);
                    let i = bad[0];
                    let sz = |l: &str| serde_json::from_str::<serde_json::Value>(l).expect("json")["size"].to_string();
                    msg += &format!("  settle {k}: fast {} ref {}\n", sz(&ra[i]), sz(&rb[i]));
                }
                {
                    let name = serde_json::from_str::<serde_json::Value>(&a[bad[0]]).expect("json")["name"].as_str().unwrap_or("n0").to_string();
                    let id = NodeId(name[1..].parse().unwrap_or(0));
                    let axes = p.fast.node(id).auto_size_axes;
                    p.fast.set_auto_size_axes(id, axes);
                    p.fast.update();
                    msg += &format!("  after forcing the auto size again: fast size {:?} (auto axes {:?})\n", p.fast.node(id).size, axes);
                }
                let first = bad[0];
                let path = serde_json::from_str::<serde_json::Value>(&a[first]).expect("json")["path"].as_str().unwrap_or("").to_string();
                for (x, y) in a.iter().zip(&b) {
                    let (vx, vy): (serde_json::Value, serde_json::Value) = (serde_json::from_str(x).expect("json"), serde_json::from_str(y).expect("json"));
                    let p = vx["path"].as_str().unwrap_or("");
                    if p.starts_with(&path) && p.matches('.').count() == path.matches('.').count() + 1 {
                        let f = |v: &serde_json::Value| format!("{} {} {} size {} pos {} scale {} rot {} present {} anchor {} origin {} auto {}", v["path"], v["name"], v["type"], v["size"], v["position"], v["scale"], v["rotation"], v["present"], v["anchor"], v["origin"], v["auto_size_axes"]);
                        msg += &format!("    child fast {}\n    child ref  {}\n", f(&vx), f(&vy));
                    }
                }
            }
            panic!("{msg}");
        }
        common::assert_caches_and_emit(&p.fast, &what);
    }
}

#[test]
fn random_trees_match_reference_mode() {
    let seeds: usize = std::env::var("OSU_UI_FUZZ_SEEDS").ok().and_then(|s| s.parse().ok()).unwrap_or(40);
    let first: u64 = std::env::var("OSU_UI_FUZZ_FIRST").ok().and_then(|s| s.parse().ok()).unwrap_or(1);
    for seed in first..=seeds as u64 {
        run(seed, 120);
    }
}

/// Equal, except that numbers may differ in their last float digits: reference mode lays out and auto sizes again every frame
/// (rounding then keeps moving), the framework and the fast tree only when something changed.
fn json_close(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    use serde_json::Value as J;
    match (a, b) {
        (J::Number(x), J::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap_or(f64::NAN), y.as_f64().unwrap_or(f64::NAN));
            (x - y).abs() <= 2e-3 + 1e-4 * x.abs().max(y.abs())
        }
        (J::Array(x), J::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| json_close(p, q)),
        (J::Object(x), J::Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| json_close(v, w))),
        _ => a == b,
    }
}
