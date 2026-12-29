//! Our stable-look pause, fail and results screens against captures of real osu! stable: where the elements sit, and how many pixels differ.
//! The 2026-12-14 captures add a NoFail play, hovered buttons and two resume targets.
//!
//! The captures are `.assets/stable-ref/09-pause.png`, `13-fail-screen.png` and `13-results.png` (stable at 1920x1080, default skin,
//! the owner's own install; gitignored, reached through the `.assets` link). The skin pictures come from `.assets/stable-skin` (the same
//! default skin) through `OSU_RS_UI_SKIN`. Without the captures or that skin the tests print `SKIPPED:` and pass.
//!
//! What is measured, on ours and on stable's picture with the same code (so the two are never read by different rules):
//! - button and panel edges: the colour runs of the pause buttons, the score box, the blue panel, the rank, PERFECT, Watch Replay and back;
//! - ink lines and boxes: the button text, the fail lines, the results header, the counts, the combo and accuracy values;
//! - mean pixel difference in regions (button interiors, panel samples), where the art behind the element cannot differ.
//!
//! `OSU_RS_COMPARE_OUT=<dir>` writes our renders and a difference picture of every shot there, for looking at.
//! A measure listed with a limit must stay inside it; the rest is printed as a measured gap.
//! The fail capture has the Back button hovered (the cursor sits on it) and carries different top-left lines than ours (stable's replay
//! hints against our practice lines), so its text is measured by place, not by width. The results capture was an Auto play: Watch
//! Replay takes Retry's place, and the Auto icon stands right of the rank.
use image::{Rgba, RgbaImage};
use osu_app::input::{InputFrame, Judging, Summary};
use osu_app::screens::{self, PauseKind, ResultView, View};
use osu_app::ui_assets::UiAssets;
use osu_menu::Img;
use osu_render::{Blend, RenderConfig, Renderer, Scene};
use std::path::{Path, PathBuf};

const W: u32 = 1920;
const H: u32 = 1080;
const FILES: [&str; 3] = ["09-pause.png", "13-fail-screen.png", "13-results.png"];

fn captures() -> Option<PathBuf> {
    let dir = std::env::var_os("OSU_RS_STABLE_CAPTURES").map(PathBuf::from).unwrap_or_else(|| super::common::root().join(".assets/stable-ref"));
    FILES.iter().all(|f| dir.join(f).is_file()).then_some(dir)
}

fn stable_skin(dir: &Path) -> Option<PathBuf> {
    let d = dir.parent()?.join("stable-skin");
    d.join("ranking-panel@2x.png").is_file().then_some(d)
}

// ---------------------------------------------------------------- rendering

/// A dark warm gradient made here, standing in for the frozen play behind the pause and fail screens.
fn backdrop() -> Vec<u8> {
    let mut px = vec![0u8; (W * H * 4) as usize];
    for y in 0..H {
        let t = y as f32 / H as f32;
        let (r, g, b) = ((110.0 * (1.0 - t) + 70.0 * t) as u8, (102.0 * (1.0 - t) + 66.0 * t) as u8, (92.0 * (1.0 - t) + 58.0 * t) as u8);
        for x in 0..W {
            let i = ((y * W + x) * 4) as usize;
            px[i] = r;
            px[i + 1] = g;
            px[i + 2] = b;
            px[i + 3] = 255;
        }
    }
    px
}

fn render_pause(r: &mut Renderer, ui: &UiAssets, bg: Img, kind: PauseKind, hover: Option<usize>, fail_text: Option<&str>) -> RgbaImage {
    render_pause_faded(r, ui, bg, kind, hover, fail_text, 1.0)
}

fn render_pause_faded(r: &mut Renderer, ui: &UiAssets, bg: Img, kind: PauseKind, hover: Option<usize>, fail_text: Option<&str>, fade: f32) -> RgbaImage {
    let v = View::new(W as f32, H as f32);
    let mut scene = Scene::new();
    scene.set_window_space(true);
    scene.image(bg.id, [960.0, 540.0], [W as f32, H as f32], 0.0, [1.0, 1.0, 1.0, 1.0], Blend::Alpha);
    screens::draw_pause_faded(&mut scene, ui, &v, kind, hover, fail_text, fade);
    r.render(&scene).expect("render");
    r.read_pixels().expect("pixels")
}

/// The play the results capture shows: Wave Island [Easy], an Auto full combo.
fn capture_summary() -> Summary {
    Summary {
        accuracy: 1.0,
        max_combo: 261,
        great: 120,
        ok: 0,
        meh: 0,
        miss: 0,
        tick_hit: 0,
        tick_miss: 0,
        tail_hit: 0,
        tail_miss: 0,
        spinner: Default::default(),
        max_basic: 120,
        max_tick: 0,
        max_tail: 0,
        mean_error_ms: None,
        unstable_rate: None,
        total_score: 457312,
        would_fail_ms: None,
        hit_errors: std::sync::Arc::from([]),
        hit_events: std::sync::Arc::from([]),
        early_ms: None,
        late_ms: None,
        span_ms: (0.0, 60_000.0),
    }
}

fn stable_songs() -> Option<PathBuf> {
    std::env::var_os("OSU_RS_STABLE_COMPARE_SONGS").map(PathBuf::from)
        .or_else(|| {
            let linked = super::common::root().join(".assets/stable-songs");
            linked.is_dir().then_some(linked)
        })
        .or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("osu!").join("Songs")))
}

/// The Wave Island set's background picture from the owner's stable Songs folder (read only).
fn results_background(r: &mut Renderer) -> Option<Img> {
    let root = stable_songs()?;
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&root).ok()?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().contains("Wave"))).collect();
    dirs.sort();
    for d in dirs {
        let mut files: Vec<PathBuf> = std::fs::read_dir(&d).ok()?.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| ["jpg", "jpeg", "png"].contains(&x.to_string_lossy().to_lowercase().as_str()))).collect();
        files.sort();
        for f in files {
            if let Ok(img) = image::open(&f) {
                let rgba = img.to_rgba8();
                let (w, h) = (rgba.width(), rgba.height());
                return r.add_image(rgba.as_raw(), w, h).map(|id| Img { id, size: [w as f32, h as f32] });
            }
        }
    }
    None
}

fn render_results(r: &mut Renderer, ui: &mut UiAssets, background: Option<Img>) -> RgbaImage {
    render_results_case(r, ui, background, &capture_summary(), &[1.0; 64])
}

fn render_results_case(r: &mut Renderer, ui: &mut UiAssets, background: Option<Img>, sm: &Summary, life: &[f32]) -> RgbaImage {
    let v = View::new(W as f32, H as f32);
    let misses = sm.miss > 0;
    let mods = if misses { vec!["nofail"] } else { vec!["autoplay"] };
    let view = ResultView {
        title: "Ben Briggs - Wave Island [Easy]",
        creator: "Gero",
        played: if misses { "Played by pp on 12/14/2026 11:42:48 AM." } else { "Played by osu! on 12/4/2026 9:07:20 AM." },
        summary: sm,
        rank: screens::rank_of(sm.accuracy, sm.miss, false),
        mods,
        life,
        geki_katu: if misses { (0,0) } else { (33, 0) },
        watched: !misses,
        since_open_ms: screens::LIFE_REVEALED_MS,
        attempts: None,
        background,
        new_best: false,
        pointer: [-100.0, -100.0],
    };
    // As the play's results do: the shown rank's letter and the back button's current frame go up.
    ui.ensure_rank(r, view.rank);
    ui.sync_back_frame(r, view.since_open_ms);
    let mut scene = Scene::new();
    screens::draw_results(&mut scene, ui, &v, &view, false);
    r.render(&scene).expect("render");
    r.read_pixels().expect("pixels")
}

// ---------------------------------------------------------------- measuring

type Rect = [u32; 4]; // x0, y0, x1, y1

fn maxdiff(a: &Rgba<u8>, b: &Rgba<u8>) -> i32 {
    (0..3).map(|c| (a[c] as i32 - b[c] as i32).abs()).max().unwrap()
}

fn sum(p: &Rgba<u8>) -> i32 {
    p[0] as i32 + p[1] as i32 + p[2] as i32
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Line {
    y0: u32,
    y1: u32,
    x0: u32,
    x1: u32,
}

/// The lines of "ink" (pixels `ink` accepts) in `rect`: groups of rows with at least `min` ink pixels.
fn ink_lines(img: &RgbaImage, rect: Rect, ink: &dyn Fn(&Rgba<u8>) -> bool, min: u32) -> Vec<Line> {
    let [x0, y0, x1, y1] = rect;
    let mut out: Vec<Line> = Vec::new();
    let mut cur: Option<Line> = None;
    let mut gap = 0;
    for y in y0..y1 {
        let xs: Vec<u32> = (x0..x1).filter(|&x| ink(img.get_pixel(x, y))).collect();
        if xs.len() as u32 >= min {
            let (lo, hi) = (*xs.first().unwrap(), *xs.last().unwrap());
            match cur.as_mut() {
                Some(l) => {
                    l.y1 = y;
                    l.x0 = l.x0.min(lo);
                    l.x1 = l.x1.max(hi);
                }
                None => cur = Some(Line { y0: y, y1: y, x0: lo, x1: hi }),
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

/// The bounding box (x0, y0, x1, y1) of the pixels `hit` accepts in `rect`, or `None`.
fn bbox(img: &RgbaImage, rect: Rect, hit: &dyn Fn(&Rgba<u8>) -> bool) -> Option<Rect> {
    let [x0, y0, x1, y1] = rect;
    let (mut lo, mut hi) = ([u32::MAX; 2], [0u32; 2]);
    for y in y0..y1 {
        for x in x0..x1 {
            if hit(img.get_pixel(x, y)) {
                lo[0] = lo[0].min(x);
                lo[1] = lo[1].min(y);
                hi[0] = hi[0].max(x);
                hi[1] = hi[1].max(y);
            }
        }
    }
    (hi[0] > 0).then_some([lo[0], lo[1], hi[0], hi[1]])
}

/// The first and last row at column `x` in `y0..y1` whose pixel `hit` accepts.
fn col_edges(img: &RgbaImage, x: u32, y0: u32, y1: u32, hit: &dyn Fn(&Rgba<u8>) -> bool) -> Option<(u32, u32)> {
    let rows: Vec<u32> = (y0..y1).filter(|&y| hit(img.get_pixel(x, y))).collect();
    rows.first().zip(rows.last()).map(|(a, b)| (*a, *b))
}

/// The first and last column at row `y` in `x0..x1` whose pixel `hit` accepts.
fn row_edges(img: &RgbaImage, y: u32, x0: u32, x1: u32, hit: &dyn Fn(&Rgba<u8>) -> bool) -> Option<(u32, u32)> {
    let cols: Vec<u32> = (x0..x1).filter(|&x| hit(img.get_pixel(x, y))).collect();
    cols.first().zip(cols.last()).map(|(a, b)| (*a, *b))
}

fn region_diff(a: &RgbaImage, b: &RgbaImage, rect: Rect) -> (f64, f64) {
    let [x0, y0, x1, y1] = rect;
    let (mut s, mut bad, mut n) = (0f64, 0u64, 0u64);
    for y in y0..y1 {
        for x in x0..x1 {
            let (p, q) = (a.get_pixel(x, y), b.get_pixel(x, y));
            s += (0..3).map(|c| (p[c] as i32 - q[c] as i32).abs() as f64).sum::<f64>() / 3.0;
            bad += (maxdiff(p, q) > 48) as u64;
            n += 1;
        }
    }
    (s / n as f64, 100.0 * bad as f64 / n as f64)
}

fn sample_diff(a: &RgbaImage, b: &RgbaImage, pts: &[(u32, u32)]) -> f64 {
    pts.iter().map(|&(x, y)| (0..3).map(|c| (a.get_pixel(x, y)[c] as i32 - b.get_pixel(x, y)[c] as i32).abs() as f64).sum::<f64>() / 3.0).sum::<f64>() / pts.len() as f64
}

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
    /// The largest absolute gap between two boxes' edges; `what` picks the edges to read (0=x0, 1=y0, 2=x1, 3=y1 indices into [x0,y0,x1,y1] are pre-split by callers).
    fn gate_edges(&mut self, name: &str, ours: Option<Rect>, stable: Option<Rect>, edges: &[usize], limit: f64) {
        match (ours, stable) {
            (Some(a), Some(b)) => {
                for &e in edges {
                    let lbl = ["x0", "y0", "x1", "y1"][e];
                    self.gate(format!("{name} {lbl}"), (a[e] as i32 - b[e] as i32).abs() as f64, limit);
                }
                self.note(format!("  {name}: stable {b:?} ours {a:?}"));
            }
            // An element present on one side only is the largest gap there is.
            (None, None) => self.note(format!("  {name}: neither picture has it")),
            _ => {
                self.gate(format!("{name} present"), 999.0, 1.0);
                self.note(format!("  {name}: ours {ours:?} stable {stable:?}"));
            }
        }
    }
    fn gate_lines(&mut self, name: &str, ours: &[Line], stable: &[Line], y_limit: f64, x_limit: f64, right_limit: f64) {
        self.gate(format!("{name} line count"), (ours.len() as i32 - stable.len() as i32).abs() as f64, 0.0);
        for (i, (a, b)) in ours.iter().zip(stable).enumerate() {
            self.gate(format!("{name} line {i} y0/y1/x0"), (a.y0 as i32 - b.y0 as i32).abs().max((a.y1 as i32 - b.y1 as i32).abs()).max((a.x0 as i32 - b.x0 as i32).abs()) as f64, y_limit.max(x_limit));
            if right_limit >= 0.0 {
                self.gate(format!("{name} line {i} x1"), (a.x1 as i32 - b.x1 as i32).abs() as f64, right_limit);
            }
            self.note(format!("      {name} line {i}: stable y{}-{} x{}-{}  ours delta y0 {:+} y1 {:+} x0 {:+} x1 {:+}", b.y0, b.y1, b.x0, b.x1, a.y0 as i32 - b.y0 as i32, a.y1 as i32 - b.y1 as i32, a.x0 as i32 - b.x0 as i32, a.x1 as i32 - b.x1 as i32));
        }
    }
}

// The pause buttons' colours, as families (the gradient runs inside each).
fn is_green(p: &Rgba<u8>) -> bool {
    p[1] > 140 && (90..215).contains(&p[0]) && p[2] < 90
}
fn is_orange(p: &Rgba<u8>) -> bool {
    // Includes the gradient's dark foot (194, 103, 0), which a stricter test cut off mid-button.
    p[0] > 165 && (80..215).contains(&p[1]) && p[2] < 85 && (p[0] as i32 - p[1] as i32) > 40
}
fn is_red(p: &Rgba<u8>) -> bool {
    p[0] > 160 && p[1] < 110 && p[2] < 90 && (p[0] as i32 - p[1] as i32) > 60
}

/// One pause or fail screen against its capture. `Back` is hovered in the fail capture.
fn compare_pause(name: &str, ours: &RgbaImage, stable: &RgbaImage, kind: PauseKind) -> Report {
    let mut rep = Report::default();
    rep.note(format!("== {name}"));
    let white = |p: &Rgba<u8>| sum(p) > 620;
    // (label, colour test, band, text band)
    type Hit = fn(&Rgba<u8>) -> bool;
    let buttons: &[(&str, Hit, Rect, Rect)] = match kind {
        PauseKind::Pause => &[
            ("Continue", is_green, [600, 200, 1320, 450], [695, 250, 1225, 385]),
            ("Retry", is_orange, [600, 450, 1320, 700], [695, 495, 1225, 630]),
            ("Back to Menu", is_red, [600, 700, 1320, 930], [695, 740, 1225, 875]),
        ],
        PauseKind::Fail => &[
            ("Retry", is_orange, [600, 450, 1320, 700], [695, 495, 1225, 630]),
            ("Back to Menu", is_red, [600, 700, 1320, 930], [695, 740, 920, 875]),
        ],
    };
    for &(label, hit, band, text_band) in buttons {
        let hit2 = |p: &Rgba<u8>| hit(p);
        let (bo, bs) = (bbox(ours, band, &hit2), bbox(stable, band, &hit2));
        rep.gate_edges(&format!("{label} button"), bo, bs, &[0, 1, 2, 3], 4.0);
        if let (Some(a), Some(b)) = (bs, bo) {
            // The solid strip left of the label: the gradient alone, no text, ghost words or chamfer.
            let strip = [b[0] + 25, b[1] + 12, b[0] + 85, b[3] - 12];
            let sstrip = [a[0] + 5, a[1] + 4, a[0] + 65, a[3] - 4];
            let (md, bad) = region_diff(ours, stable, strip);
            let _ = sstrip;
            rep.gate(format!("{label} gradient strip mean"), md, 15.0);
            rep.note(format!("      strip pixels: mean {md:.1}, over-48 {bad:.1} % (stable strip {sstrip:?})"));
        }
        let (lo, ls) = (ink_lines(ours, text_band, &white, 3), ink_lines(stable, text_band, &white, 3));
        rep.gate_lines(&format!("{label} text"), &lo, &ls, 4.0, 5.0, 8.0);
    }
    // The bottom strip: stable's blue line and the Visual Settings words.
    let blue = |p: &Rgba<u8>| p[2] > 110 && p[0] < 70 && (50..110).contains(&p[1]);
    let (eo, es) = (col_edges(ours, 1500, 950, 1020, &blue), col_edges(stable, 1500, 950, 1020, &blue));
    match (eo, es) {
        (Some(a), Some(b)) => {
            rep.gate("blue line top".into(), (a.0 as i32 - b.0 as i32).abs() as f64, 2.0);
            rep.gate("blue line height".into(), ((a.1 - a.0) as i32 - (b.1 - b.0) as i32).abs() as f64, 3.0);
            rep.note(format!("  blue line: stable rows {}-{} ours {}-{}", b.0, b.1, a.0, a.1));
        }
        _ => rep.note(format!("  blue line: ours {eo:?} stable {es:?}")),
    }
    let bs_sample = sample_diff(ours, stable, &[(1500, 984), (1000, 984), (300, 984)]);
    rep.gate("blue line colour".into(), bs_sample, 12.0);
    let ink = |p: &Rgba<u8>| sum(p) > 400;
    rep.gate_edges("Visual Settings ink", bbox(ours, [0, 992, 340, 1080], &ink), bbox(stable, [0, 992, 340, 1080], &ink), &[0, 1, 2, 3], 6.0);
    if kind == PauseKind::Fail {
        let (lo, ls) = (ink_lines(ours, [0, 20, 420, 110], &ink, 3), ink_lines(stable, [0, 20, 420, 110], &ink, 3));
        // Stable's lines are its replay hints; ours are the practice lines the app passes in. Place only.
        rep.gate_lines("fail lines", &lo, &ls, 4.0, 10.0, -1.0);
    }
    rep
}

/// One results render (skin panel or drawn default) against the capture.
fn compare_results(name: &str, ours: &RgbaImage, stable: &RgbaImage, skin: bool) -> Report {
    let mut rep = Report::default();
    rep.note(format!("== {name}"));
    let white620 = |p: &Rgba<u8>| sum(p) > 620;
    let bright560 = |p: &Rgba<u8>| sum(p) > 560;
    let ink420 = |p: &Rgba<u8>| sum(p) > 420;
    // Header lines and the Ranking picture.
    // The band ends at row 135; stop above it so the picture showing under it is not a fourth line.
    let (lo, ls) = (ink_lines(ours, [0, 0, 700, 132], &ink420, 3), ink_lines(stable, [0, 0, 700, 132], &ink420, 3));
    rep.gate_lines("header", &lo, &ls, 3.0, 4.0, 14.0);
    // The Ranking word is grey; the low-saturation test keeps the coloured background out of its box.
    let grey420 = |p: &Rgba<u8>| sum(p) > 420 && (p[0].max(p[1]).max(p[2]) as i32 - p[0].min(p[1]).min(p[2]) as i32) < 45;
    // Capped at x 1870: the bright corner of the backdrop picture sits past the word in ours.
    rep.gate_edges("Ranking ink", bbox(ours, [1350, 0, 1870, 155], &grey420), bbox(stable, [1350, 0, 1870, 155], &grey420), &[0, 1, 2, 3], 6.0);
    // The two panel boxes.
    let beige = |p: &Rgba<u8>| (p[0] as i32 - 205).abs() < 45 && (p[1] as i32 - 185).abs() < 45 && (p[2] as i32 - 145).abs() < 45 && p[0] > p[2] + 30;
    // Includes the panel gradient's dark foot (38, 91, 164), which a stricter test cut off at row 758.
    let blue = |p: &Rgba<u8>| p[0] < 90 && (70..160).contains(&p[1]) && p[2] > 140 && (p[2] as i32 - p[0] as i32) > 55;
    // Panel edges read on one column and one row each, where no word sits; a whole-box test also catches the picture behind.
    let panel_edges = |rep: &mut Report, name: &str, col: u32, rows: (u32, u32), row: u32, cols: (u32, u32), hit: &dyn Fn(&Rgba<u8>) -> bool| {
        let (eo, es) = (col_edges(ours, col, rows.0, rows.1, hit), col_edges(stable, col, rows.0, rows.1, hit));
        match (eo, es) {
            (Some(a), Some(b)) => {
                rep.gate(format!("{name} top"), (a.0 as i32 - b.0 as i32).abs() as f64, 3.0);
                rep.gate(format!("{name} bottom"), (a.1 as i32 - b.1 as i32).abs() as f64, 3.0);
            }
            _ => rep.gate(format!("{name} top/bottom present"), 999.0, 1.0),
        }
        let (eo, es) = (row_edges(ours, row, cols.0, cols.1, hit), row_edges(stable, row, cols.0, cols.1, hit));
        match (eo, es) {
            (Some(a), Some(b)) => {
                rep.gate(format!("{name} left"), (a.0 as i32 - b.0 as i32).abs() as f64, 3.0);
                rep.gate(format!("{name} right"), (a.1 as i32 - b.1 as i32).abs() as f64, 3.0);
                rep.note(format!("  {name}: rows at x{col} and cols at y{row} read on both"));
            }
            _ => rep.gate(format!("{name} left/right present"), 999.0, 1.0),
        }
    };
    panel_edges(&mut rep, "score box", 800, (140, 280), 200, (0, 900), &beige);
    panel_edges(&mut rep, "blue panel", 800, (260, 860), 400, (0, 900), &blue);
    // Gradient samples away from every word.
    let g = sample_diff(ours, stable, &[(800, 170), (800, 240)]);
    rep.gate("beige gradient".into(), g, 15.0);
    let g = sample_diff(ours, stable, &[(800, 300), (800, 500), (800, 700), (800, 830)]);
    rep.gate("blue gradient".into(), g, if skin { 8.0 } else { 15.0 });
    let (md, _) = region_diff(ours, stable, [30, 160, 250, 250]);
    rep.note(format!("  score box left (the Score word): mean {md:.1}"));
    // Score digits and the counts.
    rep.gate_edges("score digits", bbox(ours, [240, 150, 780, 260], &white620), bbox(stable, [240, 150, 780, 260], &white620), &[0, 1, 2, 3], if skin { 8.0 } else { 14.0 });
    let rows: [(u32, u32); 3] = [(320, 400), (455, 535), (590, 670)];
    // Bright and colourful, but not the panel's own blue (62, 125, 211), which is both.
    let saturated = |p: &Rgba<u8>| { let mx = p[0].max(p[1]).max(p[2]) as i32; let mn = p[0].min(p[1]).min(p[2]) as i32; mx > 170 && mx - mn > 70 && !(p[2] > 150 && p[1] < 160 && p[0] < 90) };
    for (ri, &(ry0, ry1)) in rows.iter().enumerate() {
        for (ci, (cx0, cx1)) in [(170u32, 380u32), (620, 780)].iter().enumerate() {
            let (bo, bs) = (bbox(ours, [*cx0, ry0, *cx1, ry1], &bright560), bbox(stable, [*cx0, ry0, *cx1, ry1], &bright560));
            if skin {
                rep.gate_edges(&format!("count r{}c{}", ri + 1, ci + 1), bo, bs, &[0, 1, 2, 3], 10.0);
            } else {
                // Right edges: Aller's digit widths differ from the score glyphs' by string (up to ~14 px).
                rep.gate_edges(&format!("count r{}c{}", ri + 1, ci + 1), bo, bs, &[0, 1, 3], 12.0);
                rep.gate_edges(&format!("count r{}c{}", ri + 1, ci + 1), bo, bs, &[2], 16.0);
            }
        }
        for (ci, (cx0, cx1)) in [(30u32, 175u32), (500, 625)].iter().enumerate() {
            rep.gate_edges(&format!("icon r{}c{}", ri + 1, ci + 1), bbox(ours, [*cx0, ry0, *cx1, ry1], &saturated), bbox(stable, [*cx0, ry0, *cx1, ry1], &saturated), &[0, 1, 2, 3], if skin { 8.0 } else { 12.0 });
        }
    }
    // Combo and accuracy: labels (text in the capture; pictures in the skin path) and values.
    let ink380 = |p: &Rgba<u8>| sum(p) > 380;
    for (label, reg) in [("Combo label", [0u32, 675, 320, 740]), ("Accuracy label", [400, 675, 820, 740])] {
        let (bo, bs) = (bbox(ours, reg, &ink380), bbox(stable, reg, &ink380));
        if skin {
            rep.gate_edges(label, bo, bs, &[0, 1, 2, 3], 4.0);
        } else {
            // Right edges: our text rasteriser sets "Accuracy" wider than stable's by ~17 px; read, loosely gated.
            rep.gate_edges(label, bo, bs, &[0, 1, 3], 8.0);
            rep.gate_edges(label, bo, bs, &[2], 20.0);
        }
    }
    // Preserve the original side-edge gates for the skin values. The labels are gated separately above.
    if skin {
        rep.gate_edges("combo value", bbox(ours, [0, 772, 320, 845], &bright560), bbox(stable, [0, 772, 320, 845], &bright560), &[0, 2], 12.0);
        rep.gate_edges("accuracy value", bbox(ours, [400, 772, 820, 845], &bright560), bbox(stable, [400, 772, 820, 845], &bright560), &[0, 2], 12.0);
    } else {
        rep.gate_edges("combo value", bbox(ours, [0, 740, 320, 845], &bright560), bbox(stable, [0, 740, 320, 845], &bright560), &[0, 1, 2, 3], 14.0);
        rep.gate_edges("accuracy value", bbox(ours, [400, 740, 820, 845], &bright560), bbox(stable, [400, 740, 820, 845], &bright560), &[0, 1, 2, 3], 14.0);
    }
    // The rank letter, PERFECT, the Auto icon, Watch Replay and back.
    let letter = |p: &Rgba<u8>| p[0] > 180 && p[1] > 40 && p[2] < 120 && (p[0] as i32 - p[2] as i32) > 90;
    rep.gate_edges("rank letter", bbox(ours, [1350, 120, 1920, 760], &letter), bbox(stable, [1350, 120, 1920, 760], &letter), &[0, 1, 2, 3], if skin { 8.0 } else { 12.0 });
    let perfect = |p: &Rgba<u8>| p[0] > 180 && p[1] > 90 && p[2] < 170 && (p[0] as i32 - p[2] as i32) > 70;
    rep.gate_edges("Perfect", bbox(ours, [200, 850, 950, 1070], &perfect), bbox(stable, [200, 850, 950, 1070], &perfect), &[0, 1, 2, 3], if skin { 8.0 } else { 12.0 });
    // The icon's deep blue square (its red channel is 0); teal background pixels have red to spare.
    let modblue = |p: &Rgba<u8>| p[0] < 30 && p[2] > 90 && p[1] < 160 && (p[2] as i32 - p[0] as i32) > 60;
    // Boxed tight round the icon: the dimmed backdrop's sky matches its blue past the box.
    rep.gate_edges("Auto icon", bbox(ours, [1780, 535, 1885, 635], &modblue), bbox(stable, [1780, 535, 1885, 635], &modblue), &[0, 1, 2, 3], 10.0);
    let watchblue = |p: &Rgba<u8>| p[0] < 60 && p[2] > 150 && p[1] > 90 && (p[2] as i32 - p[0] as i32) > 40;
    // From row 742: the button's blue starts at 746; the backdrop's sky above it matches the test there.
    rep.gate_edges("Watch Replay button", bbox(ours, [1300, 742, 1920, 900], &watchblue), bbox(stable, [1300, 742, 1920, 900], &watchblue), &[0, 1, 2, 3], 10.0);
    rep.gate_edges("Watch Replay text", bbox(ours, [1350, 740, 1920, 880], &bright560), bbox(stable, [1350, 740, 1920, 880], &bright560), &[0, 1, 2, 3], 12.0);
    let pink = |p: &Rgba<u8>| p[0] > 195 && p[1] < 130 && (90..210).contains(&p[2]);
    rep.gate_edges("back button", bbox(ours, [0, 990, 160, 1070], &pink), bbox(stable, [0, 990, 160, 1070], &pink), &[0, 1, 2, 3], 5.0);
    rep.gate_edges("back ink", bbox(ours, [0, 995, 160, 1070], &white620), bbox(stable, [0, 995, 160, 1070], &white620), &[0, 1, 2, 3], 8.0);
    // The graph panel's top-left corner and its green curve along the top (the capture's play errs nowhere).
    // The panel's blue (22, 90, 174) at its top; the looser test also caught the teal background past its edge.
    let darkblue = |p: &Rgba<u8>| p[2] > 150 && p[0] < 60 && (60..130).contains(&p[1]);
    let (eo, es) = (row_edges(ours, 880, 320, 850, &darkblue), row_edges(stable, 880, 320, 850, &darkblue));
    match (eo, es) {
        (Some(a), Some(b)) => {
            rep.gate("graph left".into(), (a.0 as i32 - b.0 as i32).abs() as f64, 5.0);
            rep.gate("graph right".into(), (a.1 as i32 - b.1 as i32).abs() as f64, 8.0);
        }
        _ => rep.note(format!("  graph row: ours {eo:?} stable {es:?}")),
    }
    let green_curve = |p: &Rgba<u8>| p[0] > 120 && p[1] > 170 && p[2] < 90;
    let (eo, es) = (col_edges(ours, 500, 855, 960, &green_curve), col_edges(stable, 500, 855, 960, &green_curve));
    match (eo, es) {
        (Some(a), Some(b)) => {
            rep.gate("graph curve top".into(), (a.0 as i32 - b.0 as i32).abs() as f64, 5.0);
            rep.note(format!("  graph curve at x500: stable rows {}-{} ours {}-{}", b.0, b.1, a.0, a.1));
        }
        _ => rep.note(format!("  graph curve: ours {eo:?} stable {es:?}")),
    }
    rep
}

fn load(p: &Path) -> RgbaImage {
    image::open(p).unwrap_or_else(|e| panic!("{}: {e}", p.display())).to_rgba8()
}

fn diff_picture(a: &RgbaImage, b: &RgbaImage) -> RgbaImage {
    let mut out = RgbaImage::new(a.width(), a.height());
    for (x, y, p) in out.enumerate_pixels_mut() {
        let d = maxdiff(a.get_pixel(x, y), b.get_pixel(x, y)).min(255) as u8;
        *p = Rgba([d, d, d, 255]);
    }
    out
}

#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver")]
#[test]
fn stable_screens_against_stable_captures() {
    let Some(dir) = captures() else {
        eprintln!("SKIPPED: the captures of real stable are not there (.assets/stable-ref/09-pause.png, 13-fail-screen.png, 13-results.png, or OSU_RS_STABLE_CAPTURES)");
        return;
    };
    let Some(skin) = stable_skin(&dir) else {
        eprintln!("SKIPPED: the default skin copy is not there (.assets/stable-skin)");
        return;
    };
    let Some(mut r) = pollster::block_on(Renderer::new_offscreen(W, H, RenderConfig::default())).ok() else {
        eprintln!("SKIPPED: no GPU adapter for an offscreen render");
        return;
    };
    // The captures use stable's default skin: the pictures must come from it, not from the player's own selected skin.
    osu_app::ui_assets::set_skin_choice_for_tests(skin.to_string_lossy().into_owned());
    let mut ui = UiAssets::load(&mut r);
    let bg = Img { id: r.add_image(&backdrop(), W, H).expect("backdrop uploads"), size: [W as f32, H as f32] };
    let out = std::env::var_os("OSU_RS_COMPARE_OUT").map(PathBuf::from);
    let mut over = Vec::new();
    let run = |name: &str, file: &str, ours: &RgbaImage, rep: Report, over: &mut Vec<String>| {
        let stable = load(&dir.join(file));
        assert_eq!((stable.width(), stable.height()), (W, H), "{file}");
        if let Some(o) = &out {
            std::fs::create_dir_all(o).unwrap();
            ours.save(o.join(format!("ours-{name}.png"))).unwrap();
            diff_picture(ours, &stable).save(o.join(format!("diff-{name}.png"))).unwrap();
        }
        println!("{}", rep.lines.join("\n"));
        over.extend(rep.gates.into_iter().filter(|(_, v, l)| v > l).map(|(n, v, l)| format!("{name} {n}: {v:.2} > {l:.2}")));
    };
    let pause = render_pause(&mut r, &ui, bg, PauseKind::Pause, None, None);
    let rep = compare_pause("pause", &pause, &load(&dir.join(FILES[0])), PauseKind::Pause);
    run("pause", FILES[0], &pause, rep, &mut over);
    let fail = render_pause(&mut r, &ui, bg, PauseKind::Fail, Some(1), Some("Failed at 0.0 s"));
    let rep = compare_pause("fail", &fail, &load(&dir.join(FILES[1])), PauseKind::Fail);
    run("fail", FILES[1], &fail, rep, &mut over);
    let bg_img = results_background(&mut r);
    if bg_img.is_none() {
        eprintln!("note: no Wave Island background found in the stable Songs folder; the results backdrop is flat");
    }
    let results_skin = render_results(&mut r, &mut ui, bg_img);
    let rep = compare_results("results (skin panel)", &results_skin, &load(&dir.join(FILES[2])), true);
    run("results-skin", FILES[2], &results_skin, rep, &mut over);
    let mut ui_default = ui.clone();
    ui_default.skin_results = false;
    let results_default = render_results(&mut r, &mut ui_default, bg_img);
    let rep = compare_results("results (drawn default)", &results_default, &load(&dir.join(FILES[2])), false);
    run("results-default", FILES[2], &results_default, rep, &mut over);
    assert!(over.is_empty(), "the stable screens drifted from the captures:\n{}", over.join("\n"));
}

/// The fail screen's fade-in (dim and buttons over the frozen play, measured at 300 ms in
/// `docs/research/stable-fail-resume-timings.md`), the skin's button pictures against the drawn fallback, and
/// the skin's full-window overlay picture when a skin has one.
#[cfg_attr(not(windows), ignore = "pixel compare against Direct3D-captured golden PNGs: reference/golden/SCHEMA.md says golden PNGs are only comparable on the same GPU and driver")]
#[test]
fn the_fail_fade_in_and_the_skin_button_pictures() {
    let Some(dir) = captures() else {
        eprintln!("SKIPPED: the captures of real stable are not there (.assets/stable-ref/09-pause.png, 13-fail-screen.png, 13-results.png, or OSU_RS_STABLE_CAPTURES)");
        return;
    };
    let Some(skin) = stable_skin(&dir) else {
        eprintln!("SKIPPED: the default skin copy is not there (.assets/stable-skin)");
        return;
    };
    let Some(mut r) = pollster::block_on(Renderer::new_offscreen(W, H, RenderConfig::default())).ok() else {
        eprintln!("SKIPPED: no GPU adapter for an offscreen render");
        return;
    };
    osu_app::ui_assets::set_skin_choice_for_tests(skin.to_string_lossy().into_owned());
    let ui = UiAssets::load(&mut r);
    // The default skin ships the button pictures (the capture's buttons are they, ghost words and all).
    for name in ["pause-continue", "pause-retry", "pause-back"] {
        assert!(ui.tex.contains_key(name), "the default skin's {name} was not loaded");
    }
    let bg = Img { id: r.add_image(&backdrop(), W, H).expect("backdrop uploads"), size: [W as f32, H as f32] };
    let at = |img: &RgbaImage, x: u32, y: u32| *img.get_pixel(x, y);
    // At fade 0 the screen is the frozen play alone: every sampled pixel is the backdrop's.
    let bd = RgbaImage::from_raw(W, H, backdrop()).expect("backdrop picture");
    let zero = render_pause_faded(&mut r, &ui, bg, PauseKind::Fail, Some(1), Some("Failed at 0.0 s"), 0.0);
    for &(x, y) in &[(100u32, 500u32), (760, 560), (960, 315), (40, 1030), (100, 60)] {
        let (a, b) = (at(&zero, x, y), at(&bd, x, y));
        assert!((0..3).all(|c| (a[c] as i32 - b[c] as i32).abs() <= 2), "at fade 0 pixel ({x},{y}) is {a:?}, the backdrop's is {b:?}");
    }
    // At fade 1 the faded entry point is exactly the plain screen.
    let plain = render_pause(&mut r, &ui, bg, PauseKind::Fail, Some(1), Some("Failed at 0.0 s"));
    let full = render_pause_faded(&mut r, &ui, bg, PauseKind::Fail, Some(1), Some("Failed at 0.0 s"), 1.0);
    assert_eq!(plain.as_raw(), full.as_raw(), "fade 1 differs from the plain fail screen");
    // Half-way through (150 ms of the measured 300 ms) the dim is half on and the buttons half faded over
    // it: each pixel is half the finished screen over the half-dimmed backdrop (0.6 of the frozen play).
    let half = render_pause_faded(&mut r, &ui, bg, PauseKind::Fail, Some(1), Some("Failed at 0.0 s"), 0.5);
    // A background point carries only the dim: half on, it is 0.6 of the frozen play.
    for c in 0..3 {
        let (z, h) = (at(&zero, 100, 500)[c] as f32, at(&half, 100, 500)[c] as f32);
        assert!((h - 0.6 * z).abs() <= 3.0, "at fade 0.5 the background channel {c} is {h}, 0.6 of the play is {}", 0.6 * z);
    }
    // A button point is the opaque finished button at half alpha over that half-dimmed play.
    for &(x, y) in &[(760u32, 560u32), (760, 812)] {
        let (z, h, f) = (at(&zero, x, y), at(&half, x, y), at(&full, x, y));
        for c in 0..3 {
            let expect = 0.5 * f[c] as f32 + 0.3 * z[c] as f32;
            assert!((h[c] as f32 - expect).abs() <= 8.0, "at fade 0.5 pixel ({x},{y}) channel {c} is {}, half over the half-dim is {expect}", h[c]);
        }
    }
    // Without the skin's pictures the drawn buttons stand in: same place and colours family, but the
    // picture's own art (its baked-in label and ghost words) is gone.
    let mut drawn = ui.clone();
    for name in ["pause-continue", "pause-retry", "pause-back"] {
        drawn.tex.remove(name);
    }
    let pause_pic = render_pause(&mut r, &ui, bg, PauseKind::Pause, None, None);
    let pause_drawn = render_pause(&mut r, &drawn, bg, PauseKind::Pause, None, None);
    let (md, _) = region_diff(&pause_pic, &pause_drawn, [700, 260, 1220, 380]);
    assert!(md > 5.0, "the skin picture and the drawn button render alike (mean difference {md})");
    let green = |p: &Rgba<u8>| is_green(p);
    let (bp, bdr) = (bbox(&pause_pic, [600, 200, 1320, 450], &green), bbox(&pause_drawn, [600, 200, 1320, 450], &green));
    assert!(bp.is_some() && bdr.is_some(), "no green button in the picture ({bp:?}) or drawn ({bdr:?}) render");
    let (bp, bdr) = (bp.unwrap(), bdr.unwrap());
    for e in 0..4 {
        assert!((bp[e] as i32 - bdr[e] as i32).abs() <= 6, "button edge {e}: picture {bp:?} drawn {bdr:?}");
    }
    // A skin's pause-overlay picture, when it has one, covers the window over the dimmed play.
    let red_id = r.add_image(&[255u8, 0, 0, 255].repeat(16), 4, 4).expect("overlay uploads");
    let mut overlaid = ui.clone();
    overlaid.tex.insert("pause-overlay", Img { id: red_id, size: [W as f32, H as f32] });
    let pause_over = render_pause(&mut r, &overlaid, bg, PauseKind::Pause, None, None);
    let p = at(&pause_over, 100, 500);
    assert!(p[0] > p[1] + 30 && p[0] > p[2] + 30, "the overlay picture did not cover ({p:?})");
}

/// The planted faults: each change of a picture that the compare must catch. Runs on stable's own pictures as "ours" with the
/// fault applied, so it needs the captures but no GPU.
#[test]
fn the_screen_compare_catches_planted_faults() {
    let Some(dir) = captures() else {
        eprintln!("SKIPPED: the captures of real stable are not there (.assets/stable-ref/*.png)");
        return;
    };
    let over = |r: &Report| r.gates.iter().filter(|(_, v, l)| v > l).count();
    // Stable against itself passes every gate.
    let pause = load(&dir.join(FILES[0]));
    assert_eq!(over(&compare_pause("pause", &pause, &pause, PauseKind::Pause)), 0, "the compare fails the pause capture against itself");
    let results = load(&dir.join(FILES[2]));
    assert_eq!(over(&compare_results("results", &results, &results, true)), 0, "the compare fails the results capture against itself");
    // 1. The Continue button 6 px lower.
    let mut low = pause.clone();
    for y in (250..385u32).rev() {
        for x in 690..1230 {
            low.put_pixel(x, y, *pause.get_pixel(x, y.saturating_sub(6)));
        }
    }
    assert!(over(&compare_pause("pause", &low, &pause, PauseKind::Pause)) > 0, "Continue 6 px low went unseen");
    // 2. The blue panel 8 px to the right.
    let mut right = results.clone();
    for y in 278..840 {
        for x in (8..860u32).rev() {
            right.put_pixel(x, y, *results.get_pixel(x - 8, y));
        }
    }
    assert!(over(&compare_results("results", &right, &results, true)) > 0, "blue panel 8 px right went unseen");
    // 3. PERFECT gone (painted over with the background colour beside it).
    let mut gone = results.clone();
    let bg = *results.get_pixel(1860, 950);
    for y in 880..1060 {
        for x in 270..900 {
            gone.put_pixel(x, y, bg);
        }
    }
    assert!(over(&compare_results("results", &gone, &results, true)) > 0, "a missing Perfect went unseen");
}

/// The later captures have a different pointer and map state. Measure the full pictures as well
/// as the features of each shot. The missing HUD and frozen objects make full-frame error diagnostic.
#[test]
fn december_stable_screens() {
    let Some(dir) = captures() else {
        eprintln!("SKIPPED: stable captures missing");
        return;
    };
    let Some(skin) = stable_skin(&dir) else {
        eprintln!("SKIPPED: stable skin missing");
        return;
    };
    let dir = dir.join("2026-12-14");
    if !dir.join("29-resume-off-target.png").is_file() {
        eprintln!("SKIPPED: December 14 captures missing");
        return;
    }
    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(W, H, RenderConfig::default())) else {
        eprintln!("SKIPPED: no offscreen GPU");
        return;
    };
    osu_app::ui_assets::set_skin_choice_for_tests(skin.to_string_lossy().into_owned());
    let mut ui = UiAssets::load(&mut r);
    let background = results_background(&mut r);
    let bg = if let Some(img) = background {
        // The 4:3 Wave Island picture covers the 16:9 play at 20% brightness in 26 and 29.
        let mut scene = Scene::new();
        scene.set_window_space(true);
        scene.image(img.id, [960.0, 540.0], img.size.map(|d| d * W as f32 / img.size[0]), 0.0, [0.2, 0.2, 0.2, 1.0], Blend::Alpha);
        r.render(&scene).unwrap();
        r.read_pixels().unwrap().into_raw()
    } else {
        backdrop()
    };
    let bg = Img { id: r.add_image(&bg, W, H).unwrap(), size: [W as f32, H as f32] };
    let v = View::new(W as f32, H as f32);
    use screens::ResultButton::{Replay, Retry};
    assert_eq!(screens::result_button_at(&ui, &v, false, [1400.0, 810.0]), Some(Retry));
    assert_eq!(screens::result_button_at(&ui, &v, false, [1400.0, 945.0]), Some(Replay));
    assert_eq!(screens::result_button_at(&ui, &v, true, [1400.0, 810.0]), Some(Replay));
    assert_eq!(screens::result_button_at(&ui, &v, true, [1400.0, 945.0]), None);
    let mut rep = Report::default();
    let compare = |name: &str, ours: &RgbaImage, path: &str| {
        let stable = load(&dir.join(format!("{name}.png")));
        assert_eq!(stable.dimensions(), (W, H));
        println!("{name} whole frame mean {:.2}", region_diff(ours, &stable, [0, 0, W, H]).0);
        if let Some(out) = std::env::var_os("OSU_RS_COMPARE_OUT").map(PathBuf::from) {
            std::fs::create_dir_all(&out).unwrap();
            ours.save(out.join(format!("ours-{name}{path}.png"))).unwrap();
        }
        stable
    };
    for (name, kind, hover) in [
        ("22-pause-continue", PauseKind::Pause, Some(0)),
        ("24-pause-hover-steady", PauseKind::Pause, Some(0)),
        ("27-after-play", PauseKind::Fail, None),
        ("30-fail-retry-hover", PauseKind::Fail, Some(0)),
    ] {
        let fade = if name == "22-pause-continue" { 0.66 } else { 1.0 };
        let ours = render_pause_faded(&mut r, &ui, bg, kind, hover, (kind == PauseKind::Fail).then_some("Failed at 5.0 s"), fade);
        let stable = compare(name, &ours, "");
        for (i, choice) in kind.choices().iter().enumerate() {
            let hit: fn(&Rgba<u8>) -> bool = match choice {
                screens::Choice::Continue => is_green,
                screens::Choice::Retry => is_orange,
                screens::Choice::Back => is_red,
            };
            let y = screens::button_rect(&v, kind, i).y as u32;
            let rect = [600, y - 40, 1320, y + 170];
            rep.gate_edges(&format!("{name} {choice:?}"), bbox(&ours, rect, &hit), bbox(&stable, rect, &hit), &[0, 1, 2, 3], 4.0);
            rep.gate(format!("{name} {choice:?} strip"), region_diff(&ours, &stable, [740, y + 24, 795, y + 95]).0, 15.0);
        }
    }
    for (name, at, pointer) in [("26-after-continue", [720.0, 650.0], [1120.0, 310.0]), ("29-resume-off-target", [650.0, 530.0], [1270.0, 713.0])] {
        let mut scene = Scene::new();
        scene.set_window_space(true);
        scene.image(bg.id, [960.0, 540.0], bg.size, 0.0, [1.0; 4], Blend::Alpha);
        screens::draw_resume(&mut scene, &ui, &v, at, pointer, 1000.0);
        r.render(&scene).unwrap();
        let ours = r.read_pixels().unwrap();
        let stable = compare(name, &ours, "");
        let orange = |p: &Rgba<u8>| p[0] > 235 && p[1] > 90 && p[2] < 40;
        let panel = [690, 465, 1240, 605];
        rep.gate_edges(name, bbox(&ours, panel, &orange), bbox(&stable, panel, &orange), &[0, 1, 2, 3], 4.0);
        rep.gate(format!("{name} instructions"), region_diff(&ours, &stable, [693, 476, 1227, 604]).0, 15.0);
        let white = |p: &Rgba<u8>| sum(p) > 620;
        let text = |img| ink_lines(img, [880, 484, 1215, 593], &white, 3);
        rep.gate_lines(name, &text(&ours), &text(&stable), 4.0, 5.0, 8.0);
        let [x, y] = at.map(|n| n as u32);
        let ring = [x - 55, y - 55, x + 55, y + 55];
        rep.gate_edges("target", bbox(&ours, ring, &orange), bbox(&stable, ring, &orange), &[0, 1, 2, 3], 4.0);
        assert!(!screens::resume_hit(&v, at, pointer));
        assert!(screens::resume_hit(&v, at, at));
    }
    let path = stable_songs().map(|root| root.join("934666 Ben Briggs - Wave Island/Ben Briggs - Wave Island (Gero) [Easy].osu"));
    if let (Some(bytes), Some(_)) = (path.and_then(|p| std::fs::read(p).ok()), background) {
        let map = std::sync::Arc::new(osu_core::load_playable(&bytes, &osu_core::Mods::none()).unwrap());
        let mut play = osu_app::play::PlayMode::new(map.clone());
        for ms in (0..180_000).step_by(10) {
            play.frame(ms as f64, &InputFrame::default());
        }
        let sm = play.snapshot().unwrap();
        assert_eq!(sm.miss, 120);
        let (a, b) = sm.span_ms;
        let life: Vec<_> = (0..200).map(|i| play.stats(a + (b - a) * i as f64 / 199.0).health as f32).collect();
        for skin in [true, false] {
            ui.skin_results = skin;
            let ours = render_results_case(&mut r, &mut ui, background, &sm, &life);
            let stable = compare("23-results-nofail", &ours, if skin { "-skin" } else { "-default" });
            let red = |p: &Rgba<u8>| p[0] > 210 && p[1] < 40 && p[2] < 40;
            let graph = [350, 850, 720, 1070];
            rep.gate_edges("NoFail graph", bbox(&ours, graph, &red), bbox(&stable, graph, &red), &[0, 1, 3], 4.0);
            for x in [375, 380, 400, 600] {
                let column = [x, 850, x + 1, 1070];
                rep.gate_edges(&format!("life at {x}"), bbox(&ours, column, &red), bbox(&stable, column, &red), &[1, 3], 4.0);
            }
            let letter = |p: &Rgba<u8>| p[0] > 120 && p[1] < 35 && p[2] < 70;
            let rank = [1350, 120, 1920, 740];
            rep.gate_edges("D rank", bbox(&ours, rank, &letter), bbox(&stable, rank, &letter), &[0, 1, 2, 3], if skin { 8.0 } else { 12.0 });
            let bright = |p: &Rgba<u8>| sum(p) > 560;
            for (label, rect) in [("120 misses", [610, 570, 855, 675]), ("Retry", [1360, 745, 1910, 870]), ("Watch Replay", [1360, 888, 1910, 1000])] {
                rep.gate_edges(label, bbox(&ours, rect, &bright), bbox(&stable, rect, &bright), &[0, 1, 2, 3], 12.0);
            }
        }
        check_fall(&mut r, &skin, map);
    } else {
        eprintln!("SKIPPED: NoFail and falling slider require Wave Island [Easy]");
    }
    println!("{}", rep.lines.join("\n"));
    assert!(rep.gates.iter().all(|(_, v, l)| v <= l), "December screen mismatch");
}

/// At fixed map time, isolate the fail transform from normal snaking and ball travel.
/// The fourth slider's reverse arrow passes down through the original head position in 25 and 28.
fn check_fall(r: &mut Renderer, skin: &Path, map: std::sync::Arc<osu_core::PlayableBeatmap>) {
    use osu_app::playfield::{DrawCtx, Playfield};
    let osu_app::legacy::Selection::Legacy(legacy) = osu_app::legacy::load(r, skin.to_str()).unwrap() else { panic!("stable skin required") };
    let assets = osu_app::skin::Assets::default();
    let mut field = Playfield::new(map.clone());
    field.recolour(&legacy);
    let mut judge = osu_app::play::PlayMode::new(map);
    for ms in (0..=5350).step_by(10) {
        judge.frame(ms as f64, &InputFrame::default());
    }
    let ctx = DrawCtx { assets: &assets, judge: &judge, legacy: Some(&legacy) };
    let mut draw = |alpha: f32| {
        field.fail_alpha = alpha;
        let mut scene = Scene::new();
        field.build_scene(&mut scene, 5350.0, &ctx);
        r.render(&scene).unwrap();
        let image = r.read_pixels().unwrap();
        if let Some(out) = std::env::var_os("OSU_RS_COMPARE_OUT").map(PathBuf::from) {
            image.save(out.join(format!("fall-{alpha}.png"))).unwrap();
        }
        image
    };
    let before = draw(1.0);
    let middle = draw(0.5);
    let end = draw(0.0);
    let restored = draw(1.0);
    assert!(before == restored, "retry must restore the slider mesh");
    let light = |p: &Rgba<u8>| sum(p) > 190;
    let band = [870, 200, 1050, 1050];
    let a = bbox(&before, band, &light).unwrap();
    let b = bbox(&middle, band, &light).unwrap();
    println!("Wave Island fail: bright ink {a:?} -> {b:?}");
    assert!(b[3] > a[3], "the head must fall");
    // The top of the fourth slider body must move too. A stale cached mesh
    // leaves that edge at the same height even as both circles drop.
    assert!(b[1] > a[1], "the body must tip and drop");
    assert!(bbox(&end, [0, 0, W, H], &light).is_none(), "no objects remain at the end");
}

/// Pause, fail and results with each of the owner's skins, against real stable with the same skin (2026-12-15:
/// `<skin>/4-pause.png` Esc 3 s into Wave Island [Easy]; `5-fail.png` an idle play's fail menu; `6-results.png` a
/// full Auto play). The play behind the menus is a 20 % Wave Island picture here (no objects or HUD), so the
/// whole-frame mean is diagnostic; the button and panel regions carry the skin. `OSU_RS_COMPARE_OUT` gets ours.
#[test]
fn stable_screens_with_each_skin() {
    let skins = super::stable_song_select::skin_captures();
    if skins.is_empty() {
        eprintln!("SKIPPED: no per-skin captures (.assets/stable-ref/2026-12-15/<skin>) with their skin folders");
        return;
    }
    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(W, H, RenderConfig::default())) else {
        eprintln!("SKIPPED: no offscreen GPU");
        return;
    };
    let background = results_background(&mut r);
    let bg = if let Some(img) = background {
        let mut scene = Scene::new();
        scene.set_window_space(true);
        scene.image(img.id, [960.0, 540.0], img.size.map(|d| d * W as f32 / img.size[0]), 0.0, [0.2, 0.2, 0.2, 1.0], Blend::Alpha);
        r.render(&scene).unwrap();
        r.read_pixels().unwrap().into_raw()
    } else {
        backdrop()
    };
    let bg = Img { id: r.add_image(&bg, W, H).unwrap(), size: [W as f32, H as f32] };
    let out = std::env::var_os("OSU_RS_COMPARE_OUT").map(PathBuf::from);
    for (caps, skin) in &skins {
        osu_app::ui_assets::set_skin_choice_for_tests(skin.to_string_lossy().into_owned());
        let mut ui = UiAssets::load(&mut r);
        ui.load_results(&mut r);
        let name = caps.file_name().unwrap().to_string_lossy().into_owned();
        let shots = [
            ("4-pause.png", render_pause_faded(&mut r, &ui, bg, PauseKind::Pause, None, None, 1.0), [560, 180, 1360, 900]),
            ("5-fail.png", render_pause_faded(&mut r, &ui, bg, PauseKind::Fail, None, Some("Failed at 5.0 s"), 1.0), [560, 180, 1360, 900]),
            ("6-results.png", render_results(&mut r, &mut ui, background), [0, 0, W, H]),
        ];
        for (file, ours, region) in shots {
            let stable = load(&caps.join(file));
            assert_eq!(stable.dimensions(), (W, H), "{name}/{file}");
            let (full, bad) = region_diff(&ours, &stable, [0, 0, W, H]);
            let (local, local_bad) = region_diff(&ours, &stable, region);
            println!("SKIN {name} {file}: frame {full:.2} ({bad:.2}% >48), feature {local:.2} ({local_bad:.2}% >48), skin results panel {}", ui.skin_results);
            if let Some(o) = &out {
                let o = o.join(&name);
                std::fs::create_dir_all(&o).unwrap();
                ours.save(o.join(format!("ours-{file}"))).unwrap();
                diff_picture(&ours, &stable).save(o.join(format!("diff-{file}"))).unwrap();
            }
        }
    }
}

/// A Stable-presentation Auto play against real stable with the same skin (2026-12-15: `<skin>/3-play.png`, mid
/// Auto replay of Wave Island [Easy] at 1920x1080), rendered through the full play path (`frame::compose` with a
/// legacy skin, the map's picture at the captures' measured 20 % brightness = dim 0.8).
///
/// Pinning the moment by measuring, not by eye: in the Cinia capture (the anchor skin) the HUD reads score
/// 00001875, combo 15, accuracy 100.00 %, the cursor sits on the head of the fourth object (a slider at
/// 256,192 starting 5933 ms, its number 4) and the AU icon shows. The replay leaderboard in every capture
/// reads 1,878 at 15x (default and Aristia(+trail) read 1,908 at 16x: they were taken a few hundred ms
/// later, just after that head hit scored +30), so the combo-16 transition is that head hit. The score
/// digits themselves are not expected to match stable's: stable writes its V1 score (1878 here) while
/// lazer's classic display is its ballpark conversion of the standardised score (the goldens' classic
/// scores), which the HUD shows under Stable presentation; both numbers are printed. The blue approach ring around the head in the Cinia capture measures
/// ~235 px across against the head circle's ~207 px (CS3 diameter 92.1 osu px at the 2.25 playfield scale):
/// under lazer's approach scale (4 at appearance, 1 at the hit, over the 1440 ms AR3 preempt) a ratio of
/// 235/207 leaves ~65 ms, under a start scale of 3 it leaves ~97 ms; the test takes the midpoint and
/// derives it from the judge instead: it scans our perfect Auto play for the first sample at combo 16
/// and renders 80 ms before it. It asserts that moment reads combo 15 at 100 % accuracy (printed with the
/// standardised score). The other skins' captures sit within about +-0.5 s of this moment
/// (their approach rings and the default skin's 300 judgement show it), so the playfield region is
/// diagnostic for them; the HUD regions do not depend on the exact frame.
///
/// Stable's own replay chrome is not ours and is masked out of every feature region (it still counts in
/// the whole-frame mean): the `REPLAY MODE`/`UNRANKED` text at the top, the Collections / Playback /
/// End Replay buttons at the right, and the leaderboard (`osu!` / `pp`) at the left. The playfield
/// feature region also starts below the replay text. `OSU_RS_COMPARE_OUT` gets ours and a diff per skin.
#[test]
fn stable_play_with_each_skin() {
    use osu_app::cursor::Trail;
    use osu_app::frame::compose;
    use osu_app::hud::{HudInfo, PracticeView};
    use osu_app::legacy::overlay::{KeyOverlay, ModList};
    use osu_app::offscreen::Replay;
    use osu_app::play::PlayMode;
    use osu_app::playfield::{DrawCtx, Playfield};
    use osu_core::Mods;

    let skins = super::stable_song_select::skin_captures();
    if skins.is_empty() {
        eprintln!("SKIPPED: no per-skin captures (.assets/stable-ref/2026-12-15/<skin>) with their skin folders");
        return;
    }
    let Some(songs) = stable_songs() else {
        eprintln!("SKIPPED: no stable Songs folder (OSU_RS_STABLE_COMPARE_SONGS=$PWD/.assets/stable-songs)");
        return;
    };
    let map_path = songs.join("934666 Ben Briggs - Wave Island/Ben Briggs - Wave Island (Gero) [Easy].osu");
    let Ok(bytes) = std::fs::read(&map_path) else {
        eprintln!("SKIPPED: {} is not there", map_path.display());
        return;
    };
    let mut mods = Mods::none();
    osu_app::settings::with_stable_rules(&mut mods, true);
    let map = std::sync::Arc::new(osu_core::load_playable(&bytes, &mods).expect("Wave Island [Easy]"));
    assert_eq!(map.objects[3].start_time, 5933.0, "the slider the captures show is object 3 of this map");

    // Pin the moment from the judge (see the doc comment): scan the perfect Auto play for combo 16.
    let t_pin = {
        let mut probe = PlayMode::new(std::sync::Arc::clone(&map));
        let mut replay = osu_app::autoplay::replay(&map);
        let mut last15 = None;
        let mut first16 = None;
        let mut near = Vec::new();
        for step in (0..=8000u32).step_by(10) {
            let t = f64::from(step);
            replay.advance(t, |f| probe.frame(f.time, &Replay::input_of(f)));
            let st = probe.stats(t);
            if st.combo == 15 {
                last15 = Some((t, st.score, st.accuracy));
            }
            if first16.is_none() && t > 5500.0 {
                near.push((t, st.combo, st.score, st.accuracy));
            }
            if st.combo >= 16 {
                first16 = Some(t);
                break;
            }
        }
        let (last15, first16) = (last15.expect("combo 15 in the Auto play"), first16.expect("combo 16 in the Auto play"));
        println!("PIN Wave Island [Easy] Auto: last combo-15 sample {last15:?}, first combo-16 sample {first16:.0} ms");
        let t = first16 - 80.0;
        let at = near.iter().find(|(nt, ..)| *nt == t).expect("the pinned sample was scanned");
        assert_eq!(at.1, 15, "at the pinned moment the combo is 15 (t={t})");
        assert!((at.3 - 1.0).abs() < 1e-9, "accuracy at the pinned moment is 100 %: {}", at.3);
        println!("PIN at t={t:.0} ms: combo {} standardised score {} accuracy {:.4}", at.1, at.2, at.3);
        t
    };

    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(W, H, RenderConfig::default())) else {
        eprintln!("SKIPPED: no offscreen GPU");
        return;
    };
    osu_render::set_view_state(osu_render::ViewState::default());
    let saved = osu_app::settings::current();
    osu_app::settings::update_live(|s| {
        s.presentation = osu_app::settings::Presentation::Stable;
        s.stable_rules = true;
        s.dim = 0.8;
        s.blur = 0.0;
        // lazer's default (OsuConfigManager HitLighting, true), as in the captures: without it the hit
        // lighting at the previous slider's tail is missing and reads as a faint cursor trail.
        s.hit_lighting = true;
    });
    let bg = results_background(&mut r);
    if let Some(img) = bg {
        osu_app::hub::set_background(Some(img));
    }
    let out = std::env::var_os("OSU_RS_COMPARE_OUT").map(PathBuf::from);
    // (label, region): the playfield rectangle at this window (scale 2.25, offset 384,126), below the replay text.
    let regions: [(&str, Rect); 7] = [
        ("frame", [0, 0, W, H]),
        ("playfield", [384, 170, 1536, 990]),
        ("score+acc", [1550, 0, 1920, 125]),
        ("combo", [0, 940, 320, 1080]),
        ("health", [0, 0, 1000, 75]),
        ("modicon", [1780, 130, 1920, 290]),
        ("keys", [1750, 450, 1920, 740]),
    ];
    for (caps, skin) in &skins {
        let name = caps.file_name().unwrap().to_string_lossy().into_owned();
        let osu_app::legacy::Selection::Legacy(boxed) = osu_app::legacy::load(&mut r, Some(skin.to_str().unwrap())).unwrap_or_else(|e| panic!("{name}: {e}")) else {
            panic!("{name}: not a legacy skin");
        };
        let mut legacy = *boxed;
        let assets = osu_app::skin::Assets::default();
        let mut pf = Playfield::new(std::sync::Arc::clone(&map));
        pf.recolour(&legacy);
        // The warm-up frames below are built but not rendered, so the painter's cached slider ids
        // would be unknown to the renderer at the pinned frame: upload the meshes first.
        let jobs = pf.slider_jobs();
        r.prewarm_sliders(jobs.iter().map(|(id, pts)| (*id, pts.as_slice())));
        let mut play = PlayMode::new(std::sync::Arc::clone(&map));
        let mut replay = osu_app::autoplay::replay(&map);
        let mut trail = Trail::new();
        // As the app does on a play (`App::configure_cursor`): the skin decides how the trail lays parts down.
        legacy.apply_play_settings(&osu_app::settings::current(), map.difficulty.cs, &mut trail);
        let mut keys = KeyOverlay::new();
        let mut mods_list = ModList::default();
        mods_list.push("AT");
        let mut scene = Scene::new();
        let mut input = InputFrame::default();
        let mut t = 0.0f64;
        let mouse = replay.drives_mouse();
        assert!(mouse, "a Stable Auto play counts mouse presses");
        let ours = loop {
            replay.advance(t, |f| {
                input = Replay::input_as(f, mouse);
                let counting = pf.keys_counting(f.time, play.score_completed());
                keys.observe_counting(&input, f.time, counting);
                play.frame(f.time, &input);
                trail.push(f.time, input.cursor, keys.cursor.scale(f.time));
            });
            let info = HudInfo {
                fail_ms: None,
                time_ms: t,
                rate: 1.0,
                paused: false,
                fps: 0.0,
                frame_ms: 0.0,
                window: [W as f32, H as f32],
                offset_ms: 0.0,
                offset_age_ms: None,
                auto: true,
                debug: false,
                practice: PracticeView { mouse_buttons: true, ..PracticeView::default() },
                keys,
                mods: mods_list,
                board: None,
            };
            let ctx = DrawCtx { assets: &assets, judge: &play, legacy: Some(&legacy) };
            compose(&mut scene, &mut pf, t, &input, &trail, &info, &ctx, None, None);
            if t >= t_pin {
                r.render(&scene).expect("render");
                break r.read_pixels().expect("pixels");
            }
            t = (t + 16.0).min(t_pin);
        };
        let st = play.stats(t_pin);
        let stable = load(&caps.join("3-play.png"));
        assert_eq!(stable.dimensions(), (W, H), "{name}/3-play.png");
        let mut line = format!("SKIN {name} 3-play.png pin t={t_pin:.0} combo {} score {} display {} acc {:.2}%:", st.combo, st.score, st.display_score, st.accuracy * 100.0);
        for (label, region) in &regions {
            let (md, bad) = region_diff(&ours, &stable, *region);
            line.push_str(&format!(" {label} {md:.2} ({bad:.2}% >48),"));
        }
        println!("{line}");
        if let Some(o) = &out {
            let o = o.join(&name);
            std::fs::create_dir_all(&o).unwrap();
            ours.save(o.join("ours-3-play.png")).unwrap();
            diff_picture(&ours, &stable).save(o.join("diff-3-play.png")).unwrap();
        }
        legacy.free(&mut r);
    }
    osu_app::hub::set_background(None);
    osu_app::settings::update_live(|s| *s = saved);
}
