//! Spinner pooling (lazer's `DrawablePool<DrawableSpinner>`): a spinner that comes out of the pool draws what a freshly built one draws.
//!
//! The same replay is played twice, once with pooled spinners and once with each spinner built new (`Playfield::set_spinner_pooling`),
//! and the whole tree (every node, every property the dump writes, the load state and the alive flag) of the two is compared in every
//! pass in which a spinner is alive, plus a margin. Two maps: `spinner_heavy` with lazer's own autoplay (seven spinners, one after
//! the other, so each reuses the one before) and a made-up map whose second spinner is alive while the first still fades, so a second
//! pool slot is built and both are reused later. Skips (and says so) when the reference maps or the lazer assets are missing.

use osu_judge::ReplayFrame;
use osu_lazer::argon::SkinKind;
use osu_lazer::playfield::capture::{assets, root, Capture};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

/// The passes that are compared: the time of the pass and a hash of the whole dumped tree.
struct Run {
    passes: Vec<(f64, u64)>,
    /// the particles of the `TrianglesPiece`s under the `DrawableSpinner`, per recorded pass (the Triangles skin only)
    particles: Vec<(f64, Vec<Vec<f64>>)>,
    reuses: u64,
    builds: u64,
}

/// The whole tree as the oracle's dump writes it. `triangles`: the `triangle_particles` of the Triangles skin's pieces are taken out of
/// the lines and returned (see `check_triangles_keep_particles`: a pooled `DrawableSpinner` keeps its particles, lazer's own behaviour,
/// so they are not the ones of a new spinner), as the particles of the pieces under the `DrawableSpinner`.
fn dump(cap: &mut Capture, triangles: bool) -> (Vec<String>, Vec<Vec<f64>>) {
    // SpriteText.Size computes the characters when it is read (the oracle reads every node)
    cap.tree.flush_text();
    let mut lines = Vec::new();
    osu_ui::dump::dump_node(&cap.tree, cap.tree.root(), &|id| osu_ui::dump::lifetime_state(&cap.tree, id), &mut lines);
    let mut spinner_particles = Vec::new();
    if triangles {
        let mut spinner_path = String::new();
        for line in &mut lines {
            if !line.contains("\"triangle_particles\"") && !line.contains("\"type\":\"DrawableSpinner\"") {
                continue;
            }
            let mut v: serde_json::Value = serde_json::from_str(line).expect("dump line");
            if v["type"] == "DrawableSpinner" {
                spinner_path = format!("{}.", v["path"].as_str().expect("path"));
            }
            if let Some(p) = v.as_object_mut().and_then(|o| o.remove("triangle_particles")) {
                if !spinner_path.is_empty() && v["path"].as_str().expect("path").starts_with(&spinner_path) {
                    spinner_particles.push(p.as_array().expect("particles").iter().flat_map(|q| q.as_array().expect("particle").iter().map(|x| x.as_f64().expect("number"))).collect());
                }
                *line = v.to_string();
            }
        }
    }
    (lines, spinner_particles)
}

/// Plays `cap` to `until` ms and records the passes inside the windows. `stop_at`: the index of a pass whose dump is kept and returned.
fn play(cap: &mut Capture, windows: &[(f64, f64)], until: f64, keep: Option<usize>, triangles: bool) -> (Run, Vec<String>) {
    let mut passes = Vec::new();
    let mut particles = Vec::new();
    let mut kept = Vec::new();
    let mut n = 0usize;
    loop {
        let time = cap.pass();
        let inside = windows.iter().any(|&(a, b)| time >= a && time <= b);
        if inside {
            let (lines, parts) = dump(cap, triangles);
            if !parts.is_empty() {
                particles.push((time, parts));
            }
            let mut h = DefaultHasher::new();
            lines.hash(&mut h);
            if keep == Some(passes.len()) {
                kept = lines;
            }
            passes.push((time, h.finish()));
        }
        cap.playfield.finish_frame(&mut cap.tree);
        if inside {
            cap.tree.check_caches().unwrap_or_else(|e| panic!("caches at {time}: {e}"));
        }
        n += 1;
        if time >= until || n > 1_000_000 {
            break;
        }
    }
    let (reuses, builds) = cap.playfield.spinner_pool_stats();
    (Run { passes, particles, reuses, builds }, kept)
}

/// Plays the replay pooled and fresh and asserts every recorded pass has the same tree. Returns the pooled run.
fn compare(make: &dyn Fn() -> Capture, windows: &[(f64, f64)], until: f64, triangles: bool) -> (Run, Run) {
    let mut fresh = make();
    fresh.playfield.set_spinner_pooling(false);
    let (fresh_run, _) = play(&mut fresh, windows, until, None, triangles);
    let mut pooled = make();
    let (pooled_run, _) = play(&mut pooled, windows, until, None, triangles);
    assert_eq!(fresh_run.reuses + fresh_run.builds, 0, "the fresh run pools nothing");
    assert_eq!(fresh_run.passes.len(), pooled_run.passes.len(), "the same passes");
    assert!(!fresh_run.passes.is_empty(), "the windows hold passes");
    if let Some(at) = fresh_run.passes.iter().zip(&pooled_run.passes).position(|(a, b)| a != b) {
        // run both again up to that pass and say which line differs
        let (mut a, mut b) = (make(), make());
        a.playfield.set_spinner_pooling(false);
        let (_, fresh_lines) = play(&mut a, windows, fresh_run.passes[at].0, Some(at), triangles);
        let (_, pooled_lines) = play(&mut b, windows, fresh_run.passes[at].0, Some(at), triangles);
        let line = fresh_lines.iter().zip(&pooled_lines).position(|(x, y)| x != y);
        match line {
            Some(l) => panic!("pass {at} (t={}) differs at node {l}:\nfresh : {}\npooled: {}", fresh_run.passes[at].0, fresh_lines[l], pooled_lines[l]),
            None => panic!("pass {at} (t={}) differs: {} nodes fresh, {} pooled", fresh_run.passes[at].0, fresh_lines.len(), pooled_lines.len()),
        }
    }
    (pooled_run, fresh_run)
}

fn ready(map: &str) -> bool {
    assets().join("Fonts.Torus.Torus-Regular.bin").exists() && root().join(format!("reference/maps/{map}.osu")).exists() && root().join(format!("reference/golden/{map}.NM.autoplay.json")).exists()
}

/// The spinners of a map file: `(start - preempt, end)`.
fn spinner_windows(text: &str, preempt: f64) -> Vec<(f64, f64)> {
    let mut out = Vec::new();
    let mut in_objects = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_objects = line == "[HitObjects]";
            continue;
        }
        if !in_objects {
            continue;
        }
        let f: Vec<&str> = line.split(',').collect();
        if f.len() >= 6 && f[3].parse::<u32>().is_ok_and(|t| t & 8 != 0) {
            let (start, end): (f64, f64) = (f[2].parse().expect("start"), f[5].parse().expect("end"));
            // the spinner's life, its fade out and a margin on both sides
            out.push((start - preempt - 200.0, end + 1500.0));
        }
    }
    out
}

fn check_spinner_heavy(kind: SkinKind) {
    if !ready("spinner_heavy") {
        skipped!("the lazer assets or the spinner_heavy reference map are missing");
        return;
    }
    let text = std::fs::read_to_string(root().join("reference/maps/spinner_heavy.osu")).expect("map");
    let windows = spinner_windows(&text, 1050.0);
    assert!(windows.len() >= 3, "spinner_heavy has several spinners");
    let until = windows.iter().map(|w| w.1).fold(0.0, f64::max);
    let (run, fresh) = compare(&|| Capture::with_skin("spinner_heavy", 1920, 1080, kind), &windows, until, kind == SkinKind::Triangles);
    if kind == SkinKind::Triangles {
        check_triangles_keep_particles(&run, &fresh, &windows);
    }
    assert_eq!(run.builds, 1, "one pool slot serves spinners that follow each other");
    assert_eq!(run.reuses as usize, windows.len() - 1, "every spinner after the first comes out of the pool");
    eprintln!("spinner_heavy: {} passes equal, {} reuses", run.passes.len(), run.reuses);
}

/// A pooled `DrawableSpinner` keeps the particles of its `TrianglesPiece` between uses (lazer's own behaviour, STRONG: osu-framework
/// `Triangles.Reset`, `DrawablePool`; the model the hit circles' pool has, which the oracle proved, see `main_circle_piece::TrianglesPools`):
/// `Reset(seed)` of the next use finds as many particles as it wants only when none left the top of the piece during the use before, and
/// then only places them anew, so their scales and shades are the old ones. When the count differs it makes them anew from the seed, as a
/// new spinner does. So at the first pass of a spinner that reuses the slot: the count of a new spinner's particles equal to the count
/// kept means the kept scales and shades; any other count means exactly the particles of a new spinner.
fn check_triangles_keep_particles(pooled: &Run, fresh: &Run, windows: &[(f64, f64)]) {
    let (mut kept, mut remade) = (0, 0);
    for k in 1..windows.len() {
        let inside = |t: f64| t >= windows[k].0 && t <= windows[k].1;
        let before = pooled.particles.iter().rev().find(|(t, _)| *t >= windows[k - 1].0 && *t <= windows[k - 1].1);
        let after = pooled.particles.iter().find(|(t, _)| inside(*t));
        let new = fresh.particles.iter().find(|(t, _)| inside(*t));
        let (Some((_, before)), Some((t, after)), Some((tf, new))) = (before, after, new) else { continue };
        assert_eq!(t, tf, "spinner {k}: the same first pass");
        assert_eq!(before.len(), after.len(), "spinner {k}: the same pieces");
        for (piece, ((b, a), n)) in before.iter().zip(after).zip(new).enumerate() {
            if b.len() == n.len() {
                assert_eq!(b.len(), a.len(), "spinner {k} piece {piece}: as many particles as it kept");
                for (pb, pa) in b.chunks(4).zip(a.chunks(4)) {
                    assert_eq!(pb[2..], pa[2..], "spinner {k} piece {piece}: scale and shade are the kept ones");
                }
                kept += 1;
            } else {
                assert_eq!(a, n, "spinner {k} piece {piece}: the particles of a new spinner");
                remade += 1;
            }
        }
    }
    eprintln!("triangles particles: {kept} pieces kept their particles, {remade} were made anew");
    assert!(kept + remade > 0, "some spinner reused a slot with particles");
}

#[test]
fn pooled_spinners_draw_what_new_ones_draw_argon() {
    check_spinner_heavy(SkinKind::Argon);
}

#[test]
fn pooled_spinners_draw_what_new_ones_draw_triangles() {
    check_spinner_heavy(SkinKind::Triangles);
}

/// A map whose spinners overlap: the second starts to show while the first fades out, the third and fourth follow.
fn overlapping_map() -> (String, Vec<(f64, f64)>) {
    let text = std::fs::read_to_string(root().join("reference/maps/spinner_heavy.osu")).expect("map");
    let head = &text[..text.find("[HitObjects]").expect("a hit object section")];
    let objects = ["100,100,1000,5,0,0:0:0:0:", "256,192,3000,12,0,6000,0:0:0:0:", "256,192,6100,12,0,9000,0:0:0:0:", "256,192,9100,12,0,11500,0:0:0:0:", "256,192,11600,12,0,13000,0:0:0:0:"];
    let map = format!("{head}[HitObjects]\n{}\n", objects.join("\n"));
    let windows = spinner_windows(&map, 1050.0);
    (map, windows)
}

/// The cursor goes round the middle of the playfield with the left key down.
fn spinning_frames() -> Vec<ReplayFrame> {
    (0..=4500).map(|k| {
        let time = k as f64 * 4.0;
        let angle = time * 0.02;
        ReplayFrame { time, x: 256.0 + 100.0 * angle.cos() as f32, y: 192.0 + 100.0 * angle.sin() as f32, left: true, right: false }
    }).collect()
}

fn check_overlap(kind: SkinKind) {
    if !ready("spinner_heavy") {
        skipped!("the lazer assets or the spinner_heavy reference map are missing");
        return;
    }
    let (map, windows) = overlapping_map();
    let make = || Capture::from_parts("overlap", map.as_bytes(), spinning_frames(), 1920, 1080, kind, "");
    let (run, _) = compare(&make, &windows, 14500.0, kind == SkinKind::Triangles);
    assert_eq!(run.builds, 2, "the second spinner is alive while the first still fades: two slots");
    assert_eq!(run.reuses, 2, "the third and fourth spinner reuse the two slots");
    eprintln!("overlap: {} passes equal, {} builds, {} reuses", run.passes.len(), run.builds, run.reuses);
}

#[test]
fn overlapping_pooled_spinners_draw_what_new_ones_draw_argon() {
    check_overlap(SkinKind::Argon);
}

#[test]
fn overlapping_pooled_spinners_draw_what_new_ones_draw_triangles() {
    check_overlap(SkinKind::Triangles);
}
