//! Our stable options panel (Ctrl+O) against captures of real osu! stable: where its parts sit, and what colours they are.
//!
//! The captures are `.assets/stable-options/options-02.jpg`, `05` and `06` (stable at 1920x1080, the owner's own screenshots;
//! gitignored and in the main checkout only, the worktree reaches them through the `.assets` link). They are JPEG, so edges are
//! read with a few pixels of slack. Without them the tests print `SKIPPED:` and pass.
//!
//! Our panel is rendered offscreen at 1920x1080 over a solid bright ground (stable's panel is translucent over its menu
//! picture), settled at the scroll top of the panel (against 02), at the AUDIO section (against 06, whose Master/Music/Effect
//! sliders are the same rows ours has) and at INPUT (against 05/06 for the stuck search line and the check-box pitch). What is
//! measured on ours and on stable's picture with the same code: the strip and panel edges, ink boxes of the title, subtitle,
//! search line and section heading, the first group heading's line, the group's vertical line, filled check boxes, the first
//! blue button and its gradient, the drop-down box height, slider tracks and knobs, and the check-box pitch.
//!
//! `OSU_RS_COMPARE_OUT=<dir>` writes our renders there, for looking at.
use image::{Rgba, RgbaImage};
use osu_app::options::Options;
use osu_app::settings;
use osu_render::{rgb8, RenderConfig, Renderer, Scene};
use std::path::{Path, PathBuf};

const W: u32 = 1920;
const H: u32 = 1080;
const FILES: [&str; 3] = ["options-02.jpg", "options-05.jpg", "options-06.jpg"];

fn captures() -> Option<PathBuf> {
    let dir = std::env::var_os("OSU_RS_STABLE_OPTIONS").map(PathBuf::from).unwrap_or_else(|| super::common::root().join(".assets/stable-options"));
    FILES.iter().all(|f| dir.join(f).is_file()).then_some(dir)
}

// ---------------------------------------------------------------- rendering

fn render_at(r: &mut Renderer, opt: &mut Options, icon: Option<usize>) -> RgbaImage {
    let bg = rgb8(190, 170, 130);
    let frame = |opt: &mut Options, r: &mut Renderer, scene: &mut Scene| {
        scene.clear();
        scene.set_window_space(true);
        scene.rect([0.0, 0.0], [W as f32, H as f32], bg);
        scene.set_window_space(false);
        opt.paint(scene, r, [1500.0, 500.0]);
    };
    let mut scene = Scene::new();
    // Slide in.
    for _ in 0..70 {
        frame(opt, r, &mut scene);
        std::thread::sleep(std::time::Duration::from_millis(12));
    }
    if let Some(i) = icon {
        // Click the strip icon: the panel eases its scroll to that section.
        opt.click([44.0, 176.0 + 90.1 * i as f32]);
        for _ in 0..90 {
            frame(opt, r, &mut scene);
            std::thread::sleep(std::time::Duration::from_millis(12));
        }
    }
    r.render(&scene).expect("render");
    r.read_pixels().expect("pixels")
}

// ---------------------------------------------------------------- measuring

type Rect = [u32; 4]; // x0, y0, x1, y1

fn lum(p: &Rgba<u8>) -> i32 {
    (p[0] as i32 * 3 + p[1] as i32 * 6 + p[2] as i32) / 10
}

fn bbox(img: &RgbaImage, rect: Rect, pred: &dyn Fn(&Rgba<u8>) -> bool) -> Option<Rect> {
    let [x0, y0, x1, y1] = rect;
    let (mut lo, mut hi) = ([u32::MAX, u32::MAX], [0u32, 0]);
    for y in y0..y1 {
        for x in x0..x1 {
            if pred(img.get_pixel(x, y)) {
                lo[0] = lo[0].min(x);
                lo[1] = lo[1].min(y);
                hi[0] = hi[0].max(x);
                hi[1] = hi[1].max(y);
            }
        }
    }
    (hi[0] > 0).then_some([lo[0], lo[1], hi[0], hi[1]])
}

/// Groups of rows with at least `min` ink pixels in `rect`: (y0, y1, x0, x1) of each group.
fn ink_lines(img: &RgbaImage, rect: Rect, pred: &dyn Fn(&Rgba<u8>) -> bool, min: u32) -> Vec<Rect> {
    let [x0, y0, x1, y1] = rect;
    let mut out: Vec<Rect> = Vec::new();
    let mut cur: Option<Rect> = None;
    let mut gap = 0;
    for y in y0..y1 {
        let xs: Vec<u32> = (x0..x1).filter(|&x| pred(img.get_pixel(x, y))).collect();
        if xs.len() as u32 >= min {
            match cur.as_mut() {
                Some(l) => {
                    l[3] = y;
                    l[0] = l[0].min(xs[0]);
                    l[2] = l[2].max(*xs.last().unwrap());
                }
                None => cur = Some([xs[0], y, *xs.last().unwrap(), y]),
            }
            gap = 0;
        } else if let Some(l) = cur {
            gap += 1;
            if gap > 1 {
                out.push(l);
                cur = None;
            }
        }
    }
    out.extend(cur);
    out
}

fn median(mut v: Vec<i32>) -> Option<i32> {
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}

/// The panel's right edge: the strongest dark-to-bright jump in x 620..800, median over rows.
fn panel_edge(img: &RgbaImage) -> Option<i32> {
    let mut edges = Vec::new();
    for y in (60..1020).step_by(7) {
        let row: Vec<i32> = (620..820).map(|x| lum(img.get_pixel(x, y))).collect();
        let mut best: Option<(i32, i32)> = None;
        for i in 1..row.len() - 4 {
            let d = row[i + 2..i + 5].iter().sum::<i32>() / 3 - row[i - 1..i + 2].iter().sum::<i32>() / 3;
            if best.is_none_or(|(bd, _)| d > bd) {
                best = Some((d, 620 + i as i32));
            }
        }
        if let Some((d, x)) = best
            && d > 25
        {
            edges.push(x);
        }
    }
    median(edges)
}

/// The strip's right edge: the first column (from x 60) whose median brightness down the window is past the
/// strip's near-black. Icons, the marker and the back button are brief in any column, so the median ignores them.
fn strip_edge(img: &RgbaImage) -> Option<i32> {
    (60..140u32).find(|&x| median((60..1000).step_by(3).map(|y| lum(img.get_pixel(x, y))).collect()).is_some_and(|m| m > 18)).map(|x| x as i32)
}

/// The x of a group's vertical line: the brightest column mean in x 105..150 over rows that hold groups in both pictures.
fn line_x(img: &RgbaImage) -> Option<i32> {
    let (mut best, mut bx) = (i32::MIN, None);
    for x in 105..135u32 {
        let mean: i32 = (450..760).map(|y| lum(img.get_pixel(x, y))).sum::<i32>() / 310;
        if mean > best {
            best = mean;
            bx = Some(x as i32);
        }
    }
    bx
}

fn is_pink(p: &Rgba<u8>) -> bool {
    p[0] > 170 && (60..170).contains(&p[1]) && (90..215).contains(&p[2]) && p[0] as i32 - p[1] as i32 > 60
}

fn is_fill(p: &Rgba<u8>) -> bool {
    p[0] > 180 && (70..180).contains(&p[1]) && p[2] > 110 && p[0] as i32 - p[1] as i32 > 60
}

/// Filled check boxes: row runs at x 135..170 with the fill's pink, 12 rows or more. Boxes are (x0, y0, x1, y1).
fn fill_blobs(img: &RgbaImage) -> Vec<Rect> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    let mut cur: Option<(u32, u32)> = None;
    for y in 0..H {
        let hit = (135..170).filter(|&x| is_fill(img.get_pixel(x, y))).count() >= 6;
        match cur {
            Some((a, _)) if hit => cur = Some((a, y)),
            Some(r) => {
                runs.push(r);
                cur = hit.then_some((y, y));
            }
            None => cur = hit.then_some((y, y)),
        }
    }
    runs.extend(cur);
    runs.iter()
        .filter(|&&(a, b)| b - a >= 11)
        .filter_map(|&(a, b)| bbox(img, [135, a.saturating_sub(2), 175, b + 3], &is_fill).map(|mut r| {
            r[1] = a;
            r[3] = b;
            r
        }))
        .collect()
}

fn is_blue(p: &Rgba<u8>) -> bool {
    p[2] > 110 && p[1] > 85 && p[0] < 95 && p[2] as i32 - p[0] as i32 > 45
}

/// Row runs of blue-button colour in `rect` (at least `min` per row), each as a box.
fn blue_runs(img: &RgbaImage, rect: Rect, min: u32) -> Vec<Rect> {
    let [x0, y0, x1, y1] = rect;
    let mut out = Vec::new();
    let mut cur: Option<u32> = None;
    for y in y0..y1 {
        let hit = (x0..x1).filter(|&x| is_blue(img.get_pixel(x, y))).count() as u32 >= min;
        if hit {
            if cur.is_none() {
                cur = Some(y);
            }
        } else if let Some(a) = cur.take()
            && let Some(mut r) = bbox(img, [x0, a, x1, y], &is_blue)
        {
            r[1] = a;
            r[3] = y - 1;
            out.push(r);
        }
    }
    if let Some(a) = cur
        && let Some(mut r) = bbox(img, [x0, a, x1, y1], &is_blue)
    {
        r[1] = a;
        r[3] = y1 - 1;
        out.push(r);
    }
    out.into_iter().filter(|r| r[3] - r[1] >= 25).collect()
}

/// Slider tracks: rows whose pink run in x 200..705 is long. Each is (centre y, left x, right x) at the centre row.
fn track_rows(img: &RgbaImage) -> Vec<(i32, i32, i32)> {
    let mut rows: Vec<(u32, i32, i32)> = Vec::new();
    for y in 0..H {
        let xs: Vec<u32> = (200..705).filter(|&x| is_pink(img.get_pixel(x, y))).collect();
        if xs.len() > 180 {
            rows.push((y, *xs.first().unwrap() as i32, *xs.last().unwrap() as i32));
        }
    }
    let mut out = Vec::new();
    let mut i = 0;
    while i < rows.len() {
        let mut j = i;
        while j + 1 < rows.len() && rows[j + 1].0 - rows[j].0 <= 2 {
            j += 1;
        }
        let (a, _, _) = rows[i];
        let (b, _, _) = rows[j];
        let mid = rows[(i + j) / 2];
        out.push(((a + b) as i32 / 2, mid.1, mid.2));
        i = j + 1;
    }
    out
}

/// A slider knob near a track's right end: (centre x, width) from the ring pixels off the track rows.
fn knob(img: &RgbaImage, cy: i32, right: i32) -> Option<(i32, i32)> {
    let mut lo = i32::MAX;
    let mut hi = 0;
    for dy in -11..=11i32 {
        if dy.abs() <= 1 {
            continue;
        }
        let y = cy + dy;
        if !(0..H as i32).contains(&y) {
            continue;
        }
        for x in (right - 40).max(0)..(right + 12).min(W as i32) {
            if is_pink(img.get_pixel(x as u32, y as u32)) {
                lo = lo.min(x);
                hi = hi.max(x);
            }
        }
    }
    (hi > 0 && lo != i32::MAX).then_some(((lo + hi) / 2, hi - lo + 1))
}

/// The height of the first drop-down-box-like dark run at column `x`: a run of 25..=45 rows under `thresh`.
/// (In stable's capture the language box is the only such run at x 600; stray dark pixels and short runs are skipped.)
fn dropdown_height(img: &RgbaImage, x: u32, thresh: i32) -> Option<i32> {
    let mut cur: Option<u32> = None;
    for y in 0..H {
        let hit = lum(img.get_pixel(x, y)) < thresh;
        match cur {
            Some(_) if hit => {}
            Some(a) => {
                let h = (y - a) as i32;
                if (25..=45).contains(&h) {
                    return Some(h);
                }
                cur = hit.then_some(y);
            }
            None => cur = hit.then_some(y),
        }
    }
    cur.and_then(|a| {
        let h = (H - a) as i32;
        (25..=45).contains(&h).then_some(h)
    })
}

// ---------------------------------------------------------------- the compare

#[derive(Default)]
struct Report {
    lines: Vec<String>,
    gates: Vec<(String, f64, f64)>,
}

impl Report {
    fn note(&mut self, s: String) {
        self.lines.push(s);
    }
    fn gate(&mut self, name: String, value: f64, limit: f64) {
        self.lines.push(format!("  {name}: {value:.2} (limit {limit:.2}){}", if value > limit { "   <-- OVER" } else { "" }));
        self.gates.push((name, value, limit));
    }
    /// Gate |ours - stable| for a measured pair, when both were measured.
    fn gate_diff(&mut self, name: &str, ours: Option<i32>, stable: Option<i32>, limit: i32) {
        match (ours, stable) {
            (Some(a), Some(b)) => {
                self.note(format!("  {name}: ours {a}, stable {b}"));
                self.gate(name.into(), (a - b).abs() as f64, limit as f64);
            }
            _ => self.note(format!("  {name}: ours {ours:?}, stable {stable:?} (not gated)")),
        }
    }
    fn gate_box(&mut self, name: &str, ours: Option<Rect>, stable: Option<Rect>, limit: i32) {
        match (ours, stable) {
            (Some(a), Some(b)) => {
                self.note(format!("  {name}: ours {a:?}, stable {b:?}"));
                for (i, edge) in ["x0", "y0", "x1", "y1"].iter().enumerate() {
                    self.gate(format!("{name} {edge}"), (a[i] as i32 - b[i] as i32).abs() as f64, limit as f64);
                }
            }
            _ => self.note(format!("  {name}: ours {ours:?}, stable {stable:?} (not gated)")),
        }
    }
}

const BRIGHT: fn(&Rgba<u8>) -> bool = |p| lum(p) > 160;

/// The scroll-top compare: ours at scroll 0 against options-02.
fn compare_top(ours: &RgbaImage, stable: &RgbaImage) -> Report {
    let mut rep = Report::default();
    rep.note("== scroll top (options-02)".into());
    rep.gate_diff("panel right edge", panel_edge(ours), panel_edge(stable), 3);
    rep.gate_diff("strip right edge", strip_edge(ours), strip_edge(stable), 3);
    rep.gate_box("title", bbox(ours, [250, 70, 550, 145], &BRIGHT), bbox(stable, [250, 70, 550, 145], &BRIGHT), 4);
    let pink_text = |p: &Rgba<u8>| p[0] > 170 && p[0] as i32 - p[1] as i32 > 50;
    rep.gate_box("subtitle", bbox(ours, [150, 130, 650, 180], &pink_text), bbox(stable, [150, 130, 650, 180], &pink_text), 4);
    rep.gate_box("search at top", bbox(ours, [230, 215, 560, 280], &BRIGHT), bbox(stable, [230, 215, 560, 280], &BRIGHT), 4);
    let heading_blue = |p: &Rgba<u8>| p[2] > 150 && p[1] > 120 && p[2] as i32 - p[0] as i32 > 40;
    // The heading's right edge and height are gated tight; its left edge (the width of "GENERAL" in advances)
    // is allowed 6 px: stable's own hinted advances spread the word 5 px wider than ours at the same size
    // (ink counts match, right edges match), so the left edge is a font-advance difference, not a placement one.
    match (bbox(ours, [400, 290, 700, 385], &heading_blue), bbox(stable, [400, 290, 700, 385], &heading_blue)) {
        (Some(a), Some(b)) => {
            rep.note(format!("  GENERAL heading: ours {a:?}, stable {b:?}"));
            rep.gate("GENERAL heading x0".into(), (a[0] as i32 - b[0] as i32).abs() as f64, 6.0);
            rep.gate("GENERAL heading y0".into(), (a[1] as i32 - b[1] as i32).abs() as f64, 4.0);
            rep.gate("GENERAL heading x1".into(), (a[2] as i32 - b[2] as i32).abs() as f64, 4.0);
            rep.gate("GENERAL heading y1".into(), (a[3] as i32 - b[3] as i32).abs() as f64, 4.0);
        }
        (a, b) => rep.note(format!("  GENERAL heading: ours {a:?}, stable {b:?} (not gated)")),
    }
    // First group heading: same place and size, different words, so only its top, bottom and left are gated.
    let (lo, ls) = (
        ink_lines(ours, [120, 390, 340, 445], &BRIGHT, 3).first().copied(),
        ink_lines(stable, [120, 390, 340, 445], &BRIGHT, 3).first().copied(),
    );
    match (lo, ls) {
        (Some(a), Some(b)) => {
            rep.note(format!("  first group heading: ours {a:?}, stable {b:?}"));
            for i in [0usize, 1, 3] {
                let edge = ["x0", "y0", "x1", "y1"][i];
                rep.gate(format!("first group heading {edge}"), (a[i] as i32 - b[i] as i32).abs() as f64, 3.0);
            }
        }
        _ => rep.note(format!("  first group heading: ours {lo:?}, stable {ls:?} (not gated)")),
    }
    rep.gate_diff("group line x", line_x(ours), line_x(stable), 3);
    // Filled check box: size and place across, not its row (the rows are different settings).
    let (bo, bs) = (fill_blobs(ours).first().copied(), fill_blobs(stable).first().copied());
    match (bo, bs) {
        (Some(a), Some(b)) => {
            rep.note(format!("  first filled check: ours {a:?}, stable {b:?}"));
            rep.gate("check width".into(), ((a[2] - a[0]) as i32 - (b[2] - b[0]) as i32).abs() as f64, 3.0);
            rep.gate("check height".into(), ((a[3] - a[1]) as i32 - (b[3] - b[1]) as i32).abs() as f64, 3.0);
            rep.gate("check left".into(), (a[0] as i32 - b[0] as i32).abs() as f64, 3.0);
            rep.gate("check right".into(), (a[2] as i32 - b[2] as i32).abs() as f64, 3.0);
        }
        _ => rep.note(format!("  first filled check: ours {bo:?}, stable {bs:?} (not gated)")),
    }
    // First blue button: size and place across, not its row.
    let (btn_o, btn_s) = (blue_runs(ours, [100, 300, 710, 900], 200).first().copied(), blue_runs(stable, [100, 300, 710, 900], 200).first().copied());
    match (btn_o, btn_s) {
        (Some(a), Some(b)) => {
            rep.note(format!("  first blue button: ours {a:?}, stable {b:?}"));
            rep.gate("button left".into(), (a[0] as i32 - b[0] as i32).abs() as f64, 3.0);
            rep.gate("button right".into(), (a[2] as i32 - b[2] as i32).abs() as f64, 3.0);
            rep.gate("button height".into(), ((a[3] - a[1]) as i32 - (b[3] - b[1]) as i32).abs() as f64, 3.0);
            // The gradient, sampled down a clear column (x 250 is left of both buttons' centred text).
            for d in [2u32, 8, 14, 24, 34] {
                let (p, q) = (ours.get_pixel(250, a[1] + d), stable.get_pixel(250, b[1] + d));
                let md = (0..3).map(|c| (p[c] as i32 - q[c] as i32).abs()).max().unwrap();
                rep.gate(format!("button colour at +{d}"), md as f64, 12.0);
            }
        }
        _ => rep.note(format!("  first blue button: ours {btn_o:?}, stable {btn_s:?} (not gated)")),
    }
    // Drop-down box height, read at x 600 in both pictures with the same finder (ours' first box at scroll 0
    // is Frame limiter, stable's in 02 is its language box; only the height is compared).
    let ours_h = dropdown_height(ours, 600, 32);
    let stable_h = dropdown_height(stable, 600, 32);
    rep.gate_diff("dropdown box height", ours_h, stable_h, 4);
    rep
}

/// Consecutive slider tracks with a row pitch between 45 and 60: the volume-like triples.
fn track_triple(tracks: &[(i32, i32, i32)]) -> Option<Vec<(i32, i32, i32)>> {
    tracks.windows(3).find(|w| (45..=60).contains(&(w[1].0 - w[0].0)) && (45..=60).contains(&(w[2].0 - w[1].0))).map(|w| w.to_vec())
}

fn compare_sliders(ours: &RgbaImage, stable: &RgbaImage) -> Report {
    let mut rep = Report::default();
    rep.note("== sliders at AUDIO (options-06)".into());
    let (to, ts) = (track_rows(ours), track_rows(stable));
    rep.note(format!("  tracks ours {to:?}\n  tracks stable {ts:?}"));
    let (vo, vs) = (track_triple(&to), track_triple(&ts));
    let (ho, hs) = (vo.is_some(), vs.is_some());
    match (vo, vs) {
        (Some(a), Some(b)) => {
            for i in 0..3 {
                rep.gate(format!("slider {i} track left"), (a[i].1 - b[i].1).abs() as f64, 5.0);
            }
            rep.gate("slider pitch 1".into(), ((a[1].0 - a[0].0) - (b[1].0 - b[0].0)).abs() as f64, 3.0);
            rep.gate("slider pitch 2".into(), ((a[2].0 - a[1].0) - (b[2].0 - b[1].0)).abs() as f64, 3.0);
            // The first slider of the triple is Master in both, at 100%: its knob sits at the track's right end in both.
            let (ko, ks) = (knob(ours, a[0].0, a[0].2), knob(stable, b[0].0, b[0].2));
            match (ko, ks) {
                (Some((x, w)), Some((y, v))) => {
                    rep.note(format!("  Master knob: ours centre {x} width {w}, stable centre {y} width {v}"));
                    rep.gate("Master knob centre x".into(), (x - y).abs() as f64, 5.0);
                    rep.gate("Master knob width".into(), (w - v).abs() as f64, 4.0);
                }
                _ => rep.note(format!("  Master knob: ours {ko:?}, stable {ks:?} (not gated)")),
            }
        }
        _ => rep.note(format!("  slider triples: ours {ho}, stable {hs} (not gated)")),
    }
    rep
}

/// The stuck search line and the check-box pitch, from the INPUT render against 05/06.
fn compare_input(ours: &RgbaImage, stable05: &RgbaImage, stable06: &RgbaImage) -> Report {
    let mut rep = Report::default();
    rep.note("== stuck search and check pitch (options-05/06)".into());
    rep.gate_box("stuck search", bbox(ours, [230, 0, 560, 95], &BRIGHT), bbox(stable06, [230, 0, 560, 95], &BRIGHT), 4);
    let pitch = |img: &RgbaImage| -> Option<i32> {
        let blobs = fill_blobs(img);
        blobs.windows(2).filter_map(|w| {
            let d = w[1][1] as i32 - w[0][1] as i32;
            (40..=70).contains(&d).then_some(d)
        }).next()
    };
    rep.gate_diff("check pitch (INPUT pair vs 05)", pitch(ours), pitch(stable05), 3);
    let (bo, bs) = (fill_blobs(ours).first().copied(), fill_blobs(stable05).first().copied());
    match (bo, bs) {
        (Some(a), Some(b)) => {
            rep.note(format!("  first filled check (INPUT): ours {a:?}, stable05 {b:?}"));
            rep.gate("check (INPUT) width".into(), ((a[2] - a[0]) as i32 - (b[2] - b[0]) as i32).abs() as f64, 3.0);
            rep.gate("check (INPUT) height".into(), ((a[3] - a[1]) as i32 - (b[3] - b[1]) as i32).abs() as f64, 3.0);
            rep.gate("check (INPUT) left".into(), (a[0] as i32 - b[0] as i32).abs() as f64, 3.0);
        }
        _ => rep.note(format!("  first filled check (INPUT): ours {bo:?}, stable05 {bs:?} (not gated)")),
    }
    rep
}

fn load(p: &Path) -> RgbaImage {
    image::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())).to_rgba8()
}

#[test]
fn stable_options_against_stable_captures() {
    let Some(dir) = captures() else {
        eprintln!("SKIPPED: the captures of real stable are not there (.assets/stable-options/options-02.jpg, 05, 06, or OSU_RS_STABLE_OPTIONS): this compare needs the owner's own screenshots");
        return;
    };
    let Some(mut r) = pollster::block_on(Renderer::new_offscreen(W, H, RenderConfig::default())).ok() else {
        eprintln!("SKIPPED: no GPU adapter for an offscreen render");
        return;
    };
    // Settings the measures lean on: the volume sliders at 100/80/80 like the capture's, and filled
    // check boxes where a pair stands together. Restored before any assert, live only (no file is written in a test).
    let orig = settings::current();
    settings::update_live(|s| {
        s.master = 1.0;
        s.music = 0.8;
        s.hitsound = 0.8;
        s.dim = 0.8;
        s.check_updates = true;
        s.stable_rules = true;
        s.hit_lighting = true;
        s.lighten_during_breaks = true;
        s.raw_input = true;
        s.disable_mouse_buttons = true;
    });
    let mut opt = Options::default();
    opt.set_open(true);
    let ours_top = render_at(&mut r, &mut opt, None);
    let ours_audio = render_at(&mut r, &mut opt, Some(3));
    let ours_input = render_at(&mut r, &mut opt, Some(5));
    settings::update_live(|s| *s = orig.clone());
    if let Some(out) = std::env::var_os("OSU_RS_COMPARE_OUT").map(PathBuf::from) {
        std::fs::create_dir_all(&out).unwrap();
        ours_top.save(out.join("ours-options-top.png")).unwrap();
        ours_audio.save(out.join("ours-options-audio.png")).unwrap();
        ours_input.save(out.join("ours-options-input.png")).unwrap();
    }
    let (s02, s05, s06) = (load(&dir.join(FILES[0])), load(&dir.join(FILES[1])), load(&dir.join(FILES[2])));
    for (img, f) in [(&s02, FILES[0]), (&s05, FILES[1]), (&s06, FILES[2])] {
        assert_eq!((img.width(), img.height()), (W, H), "{f}");
    }
    let mut over = Vec::new();
    for rep in [compare_top(&ours_top, &s02), compare_sliders(&ours_audio, &s06), compare_input(&ours_input, &s05, &s06)] {
        println!("{}", rep.lines.join("\n"));
        over.extend(rep.gates.into_iter().filter(|(_, v, l)| v > l).map(|(n, v, l)| format!("{n}: {v:.2} > {l:.2}")));
    }
    assert!(over.is_empty(), "the stable options panel drifted from the captures:\n{}", over.join("\n"));
}

/// The planted faults: changes of stable's own picture that the compare must catch. Needs the captures, no GPU.
#[test]
fn the_options_compare_catches_planted_faults() {
    let Some(dir) = captures() else {
        eprintln!("SKIPPED: the captures of real stable are not there (.assets/stable-options/)");
        return;
    };
    let stable = load(&dir.join(FILES[0]));
    let over = |r: &Report| r.gates.iter().filter(|(_, v, l)| v > l).count();
    assert_eq!(over(&compare_top(&stable, &stable)), 0, "the compare fails stable against stable");
    // 1. The title 6 px lower.
    let mut low = stable.clone();
    for y in (70..145u32).rev() {
        for x in 250..550 {
            low.put_pixel(x, y, *stable.get_pixel(x, y.saturating_sub(6)));
        }
    }
    assert!(over(&compare_top(&low, &stable)) > 0, "title 6 px low went unseen");
    // 2. The first blue button 8 px to the right.
    let mut right = stable.clone();
    for y in 754..794 {
        let edge = *stable.get_pixel(139, y);
        for x in (148..680u32).rev() {
            right.put_pixel(x, y, *stable.get_pixel(x - 8, y));
        }
        for x in 140..148 {
            right.put_pixel(x, y, edge);
        }
    }
    assert!(over(&compare_top(&right, &stable)) > 0, "button 8 px right went unseen");
}
