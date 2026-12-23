//! Our stable-look song select against captures of real osu! stable: where the elements sit, and how many pixels differ.
//!
//! The captures are `.assets/stable-ref/*.png` (stable at 1920x1080, default skin, the owner's own install; gitignored and in the
//! main checkout only, the worktree reaches them through the `.assets` link). NOT `crates/osu-menu/proof/stable-1to1`: those are
//! our own renders. The maps are the ten sets of the owner's `%LOCALAPPDATA%\osu!\Songs` (read only, scanned into a temp
//! cache). Without the captures or the Songs folder the test prints `SKIPPED:` and passes.
//!
//! What is measured, on ours and on stable's picture with the same code (so the two are never read by different rules):
//! - bands: the horizontal edges of the list panels (right strip of the list, three columns that must all show the edge);
//! - body left edge of each panel band (where the panel colour starts), which holds the stagger of the rows;
//! - ink lines: the text and star lines of a region (y range and x range of the bright or dark pixels);
//! - mean pixel difference and share of pixels off by more than 48 in a region.
//!
//! `OSU_RS_COMPARE_OUT=<dir>` writes our render and a difference picture of every shot there, for looking at.
//! A region listed in `GATED` must stay inside its limits; the rest is printed as a measured gap.
use image::{Rgba, RgbaImage};
use osu_app::menu_images::{self, MenuImages};
use osu_app::ui_assets::UiAssets;
use osu_library::Library;
use osu_menu::{Event, Key, Menu, SortMode};
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const W: u32 = 1920;
const H: u32 = 1080;

/// One capture and the state of the menu it shows.
struct Shot {
    file: &'static str,
    set: &'static str,
    version: &'static str,
    mouse: [f32; 2],
    overlay: bool,
    /// Mod keys pressed in the overlay.
    mods: &'static [Key],
}

const SHOTS: &[Shot] = &[
    Shot { file: "01-song-select.png", set: "Sunflower", version: "Collab Normal", mouse: [960.0, 540.0], overlay: false, mods: &[] },
    Shot { file: "02-song-select-b.png", set: "LP", version: "Insane", mouse: [960.0, 540.0], overlay: false, mods: &[] },
    Shot { file: "03-song-select-newbeginnings.png", set: "Wave Island", version: "Easy", mouse: [1300.0, 240.0], overlay: false, mods: &[] },
    Shot { file: "04-mods.png", set: "Wave Island", version: "Easy", mouse: [1300.0, 240.0], overlay: true, mods: &[] },
];

// December 14, default skin. Each rectangle covers the feature under comparison.
// Also report the entire frame, including cursor, trails, scores and practice controls.
const DECEMBER: &[(&str, Rect)] = &[
    ("14-group-dropdown.png", [1250, 78, 1520, 632]),
    ("15-sort-window.png", [1630, 78, 1898, 373]),
    ("16-options-window.png", [452, 237, 1472, 880]),
    ("17-search-wave.png", [1408, 113, 1920, 184]),
    ("18-artist-settled.png", [1040, 114, 1920, 953]),
    ("19-difficulty-settled.png", [1040, 114, 1920, 953]),
    ("20-no-group-settled.png", [1040, 114, 1920, 953]),
    ("21-title-settled.png", [1040, 114, 1920, 953]),
    ("31-wave-rest.png", [1040, 114, 1920, 953]),
];

fn captures() -> Option<PathBuf> {
    let dir = std::env::var_os("OSU_RS_STABLE_CAPTURES").map(PathBuf::from).unwrap_or_else(|| super::common::root().join(".assets/stable-ref"));
    SHOTS.iter().all(|s| dir.join(s.file).is_file()).then_some(dir)
}

fn stable_songs() -> Option<PathBuf> {
    let dir = match std::env::var_os("OSU_RS_STABLE_COMPARE_SONGS") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("osu!").join("Songs"),
    };
    dir.is_dir().then_some(dir)
}

// ---------------------------------------------------------------- rendering

struct Lab {
    r: Renderer,
    lib: Arc<Library>,
    _tmp: tempfile::TempDir,
}

fn lab(songs: &Path) -> Option<Lab> {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    std::fs::create_dir_all(&cache).unwrap();
    osu_library::refresh_stable_cache(songs, &cache).expect("scan of the stable Songs folder");
    let lib = Library::open_with_stable(None, &tmp.path().join("songs"), Some(&cache), Some(songs)).expect("library");
    // Star ratings of the stable sets come from the background rater, as in the app.
    let worker = osu_library::StarWorker::start(&lib, &cache);
    let mut stars = Vec::new();
    for _ in 0..600 {
        stars.extend(worker.drain());
        if worker.is_finished() {
            stars.extend(worker.drain());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let mut lib = lib;
    lib.apply_stars(&stars);
    let r = pollster::block_on(Renderer::new_offscreen(W, H, RenderConfig::default())).ok()?;
    Some(Lab { r, lib: Arc::new(lib), _tmp: tmp })
}

fn render(lab: &mut Lab, shot: &Shot) -> RgbaImage {
    let lib = Arc::clone(&lab.lib);
    let mut menu = Menu::new(Arc::clone(&lib));
    let ui = UiAssets::load(&mut lab.r);
    if let Some(u) = ui.menu_ui() {
        menu.set_ui(u);
    }
    osu_app::ui_assets::install_menu_pictures();
    menu_images::reserve_slots(&mut lab.r, &mut menu);
    let mut images = MenuImages::new(Arc::clone(&lib));
    let d = lib
        .sets()
        .iter()
        .enumerate()
        .filter(|(_, s)| s.title == shot.set)
        .flat_map(|(i, s)| s.difficulties.iter().enumerate().filter(|(_, d)| d.name == shot.version).map(move |(k, _)| osu_library::DifficultyRef { set: osu_library::SetId(i), index: k }))
        .next()
        .unwrap_or_else(|| panic!("{} [{}] is not in the stable Songs folder", shot.set, shot.version));
    assert!(menu.select(d));
    menu.handle(Event::Resized { width: W, height: H });
    match &shot.file[..2] {
        "14" => { menu.handle(Event::Click { x: 1400.0, y: 55.0 }); }
        "15" | "16" => {
            menu.set_sort(SortMode::Stars, false);
            if shot.file.starts_with("15") {
                menu.handle(Event::Click { x: 1750.0, y: 55.0 });
            } else if shot.file.starts_with("16") {
                menu.handle(Event::Key(Key::F(3)));
            }
        }
        "17" => {
            menu.handle(Event::Text("wave".into()));
            assert_eq!(menu.result_counts(), (1, 4));
        }
        "20" | "21" => {
            menu.handle(Event::Click { x: 1610.0, y: 94.0 }); // By Difficulty
            menu.handle(Event::Click { x: 1800.0, y: 94.0 }); // No Grouping
            assert_eq!(menu.sort(), SortMode::Stars);
            if shot.file.starts_with("21") {
                menu.handle(Event::Click { x: 1750.0, y: 55.0 });
                menu.handle(Event::Click { x: 1750.0, y: 352.0 });
                assert_eq!(menu.sort(), SortMode::Title);
            }
        }
        "sk" => {
            // The per-skin captures (`<skin>/1-song-select.png`, `<skin>/2-mods.png`): search "wave", and the owner's
            // local D on Wave Island Easy (rank icon visible in both). No player data is opened.
            menu.handle(Event::Text("wave".into()));
            assert_eq!(menu.result_counts(), (1, 4));
            let md5 = lib.difficulty(d).unwrap().1.md5.as_deref().unwrap().to_string();
            menu.set_local_ranks(&[(md5, "D".into())].into());
        }
        "31" => {
            // Wave Island Easy has a local D in the post-play capture. No player data is opened.
            let md5 = lib.difficulty(d).unwrap().1.md5.as_deref().unwrap().to_string();
            menu.set_local_ranks(&[(md5, "D".into())].into());
        }
        "18" | "19" => {
            let x = if shot.file.starts_with("18") { 1470.0 } else { 1610.0 };
            menu.handle(Event::Click { x, y: 94.0 });
            assert!(menu.list_rows().iter().all(|row| row.header && !row.open));
        }
        _ => {}
    }
    menu.handle(Event::MouseMove { x: shot.mouse[0], y: shot.mouse[1] });
    let mut scene = Scene::new();
    let frame = |menu: &mut Menu, images: &mut MenuImages, r: &mut Renderer, scene: &mut Scene| {
        menu.update(0.05);
        scene.clear();
        menu.build(scene, W, H);
        images.pump(menu, r);
    };
    for i in 0..400 {
        frame(&mut menu, &mut images, &mut lab.r, &mut scene);
        if i > 40 && images.pending == 0 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    if shot.overlay {
        menu.handle(Event::Key(Key::F(1)));
        for k in shot.mods {
            menu.handle(Event::Key(*k));
        }
    }
    for _ in 0..40 {
        frame(&mut menu, &mut images, &mut lab.r, &mut scene);
    }
    lab.r.render(&scene).expect("render");
    lab.r.read_pixels().expect("pixels")
}

// ---------------------------------------------------------------- measuring

type Rect = [u32; 4]; // x0, y0, x1, y1

fn maxdiff(a: &Rgba<u8>, b: &Rgba<u8>) -> i32 {
    (0..3).map(|c| (a[c] as i32 - b[c] as i32).abs()).max().unwrap()
}

fn lum(p: &Rgba<u8>) -> i32 {
    (p[0] as i32 * 3 + p[1] as i32 * 6 + p[2] as i32) / 10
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

/// What a list pixel is: 1 blue difficulty panel, 2 pink set panel, 3 the white selected panel, 0 anything else (background, shadow, text).
fn kind(p: &Rgba<u8>) -> u8 {
    let (r, g, b) = (p[0] as i32, p[1] as i32, p[2] as i32);
    if r < 70 && b > 190 && (100..215).contains(&g) {
        1
    } else if r > 170 && g < 140 && (90..215).contains(&b) && r - g > 70 {
        2
    } else if r > 165 && g > 165 && b > 165 && r.max(g).max(b) - r.min(g).min(b) < 40 {
        3
    } else {
        0
    }
}

/// The list panels of one picture, top to bottom: (kind, first row, last row) of each run of rows that show one panel colour at three
/// columns of the right strip, 60 rows or more. The cut-off first and last panels (under the bars) are left out by `y0`/`y1`.
fn panels(img: &RgbaImage, y0: u32, y1: u32) -> Vec<(u8, u32, u32)> {
    let cols = [1760u32, 1800, 1850];
    let row_kind = |y: u32| {
        let k = kind(img.get_pixel(cols[0], y));
        if k != 0 && cols.iter().all(|&x| kind(img.get_pixel(x, y)) == k) { k } else { 0 }
    };
    let mut out: Vec<(u8, u32, u32)> = Vec::new();
    let mut cur: Option<(u8, u32, u32)> = None;
    for y in y0..y1 {
        let k = row_kind(y);
        match cur {
            Some((ck, s, _)) if ck == k => cur = Some((ck, s, y)),
            Some(c) => {
                // Text and stars may cut a run for a row or two: a different row kind of 0 only ends the run after 3 rows.
                if k == 0 && (1..=3).all(|d| row_kind((y + d).min(y1)) == 0) || k != 0 {
                    out.push(c);
                    cur = (k != 0).then_some((k, y, y));
                }
            }
            None => cur = (k != 0).then_some((k, y, y)),
        }
    }
    out.extend(cur);
    out.retain(|&(_, a, b)| b - a >= 60);
    out
}

/// Where the body colour of the panel starts at row `y` (the first x from 1000 that holds the panel's kind for 14 pixels).
fn body_left(img: &RgbaImage, k: u8, y: u32) -> Option<u32> {
    (1000..1700).find(|&x| (x..x + 14).all(|i| kind(img.get_pixel(i, y)) == k))
}

fn region_diff(a: &RgbaImage, b: &RgbaImage, rect: Rect) -> (f64, f64) {
    let [x0, y0, x1, y1] = rect;
    let (mut sum, mut bad, mut n) = (0f64, 0u64, 0u64);
    for y in y0..y1 {
        for x in x0..x1 {
            let (p, q) = (a.get_pixel(x, y), b.get_pixel(x, y));
            sum += (0..3).map(|c| (p[c] as i32 - q[c] as i32).abs() as f64).sum::<f64>() / 3.0;
            bad += (maxdiff(p, q) > 48) as u64;
            n += 1;
        }
    }
    (sum / n as f64, 100.0 * bad as f64 / n as f64)
}

// ---------------------------------------------------------------- the compare

/// A named region of the black chrome, compared line by line and pixel by pixel.
struct Region {
    name: &'static str,
    rect: Rect,
    /// Largest allowed offset of a line's edges in px (`None`: measured and printed, not gated).
    limit: Option<i32>,
}

const CHROME: &[Region] = &[
    Region { name: "header text", rect: [0, 0, 700, 130], limit: Some(2) },
    Region { name: "group and sort", rect: [1030, 25, 1915, 82], limit: None },
    Region { name: "ranking box", rect: [0, 160, 520, 300], limit: None },
    Region { name: "bottom buttons", rect: [310, 960, 780, 1080], limit: Some(2) },
    Region { name: "back button", rect: [0, 990, 135, 1065], limit: Some(2) },
];

#[derive(Default)]
struct Report {
    lines: Vec<String>,
    /// (name, measured, limit) of the gated measures.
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
}

fn compare(shot: &Shot, ours: &RgbaImage, stable: &RgbaImage) -> Report {
    let mut rep = Report::default();
    rep.note(format!("== {} ({} [{}])", shot.file, shot.set, shot.version));
    if !shot.overlay {
        // The list. Stable's scroll rest differs between captures (the selected panel sits at 495, 515 and 625 in three of them), so the
        // panels are matched by kind and nearest top, and the selected one is read on its own.
        let (po, ps) = (panels(ours, 116, 850), panels(stable, 116, 850));
        rep.note(format!("  panels (kind, top, bottom) ours {po:?}
                             stable {ps:?}"));
        for &(k, t, b) in &ps {
            match po.iter().filter(|p| p.0 == k).min_by_key(|p| (p.1 as i32 - t as i32).abs()) {
                Some(&(_, ot, ob)) => {
                    // Blue and white panels only (pink ones carry the map art and are hard to bound); the same row in both pictures.
                    if k != 2 && b - t >= 112 && (ot as i32 - t as i32).abs() < 30 {
                        rep.gate(format!("panel kind {k} at {t}: height"), ((ob - ot) as i32 - (b - t) as i32).abs() as f64, 3.0);
                        if let (Some(a), Some(c)) = (body_left(ours, k, ot + 6), body_left(stable, k, t + 6)) {
                            rep.gate(format!("panel kind {k} at {t}: body left"), (a as i32 - c as i32).abs() as f64, 6.0);
                        }
                    }
                    rep.note(format!(
                    "  panel kind {k} {t}-{b}: ours {ot}-{ob} (top {:+}, height {:+}), body left stable {:?} ours {:?}",
                    ot as i32 - t as i32,
                    (ob - ot) as i32 - (b - t) as i32,
                    body_left(stable, k, t + 6),
                    body_left(ours, k, ot + 6)
                    ))
                }
                None => rep.note(format!("  panel kind {k} {t}-{b}: ours has none")),
            }
        }
        // The map picture left of the list: mean signed brightness error (ours minus stable's), per channel mean.
        let bias = {
            let (mut sum, mut n) = (0f64, 0f64);
            for y in (300..940).step_by(4) {
                for x in (0..1000).step_by(4) {
                    let (a, b) = (ours.get_pixel(x, y), stable.get_pixel(x, y));
                    sum += (0..3).map(|c| a[c] as f64 - b[c] as f64).sum::<f64>() / 3.0;
                    n += 1.0;
                }
            }
            sum / n
        };
        rep.gate("picture brightness bias (ours - stable)".into(), bias.abs(), 8.0);
        let (md, bad) = region_diff(ours, stable, [1050, 115, 1915, 850]);
        rep.note(format!("  list pixels (art differs): mean {md:.1}, over-48 {bad:.1} %"));
        for reg in CHROME {
            let ink = |p: &Rgba<u8>| lum(p) > 150;
            let (lo, ls) = (ink_lines(ours, reg.rect, &ink, 2), ink_lines(stable, reg.rect, &ink, 2));
            rep.note(format!("  [{}] lines: ours {} stable {}", reg.name, lo.len(), ls.len()));
            if reg.limit.is_some() {
                rep.gate(format!("[{}] line count differs", reg.name), (lo.len() as i32 - ls.len() as i32).abs() as f64, 0.0);
            }
            for (i, (a, b)) in lo.iter().zip(&ls).enumerate() {
                let d = [a.y0 as i32 - b.y0 as i32, a.y1 as i32 - b.y1 as i32, a.x0 as i32 - b.x0 as i32, a.x1 as i32 - b.x1 as i32];
                if let Some(lim) = reg.limit {
                    // The header's first line (title) and last line (star rating, whose digits are our lazer rating) differ in width by
                    // the fonts and the numbers, not by place: their right edges are read, not gated; the title's by 8 px.
                    let right = match (reg.name, i) {
                        ("header text", 0) => 8,
                        ("header text", 3) => i32::MAX,
                        // Right edges: stable's hinted font and ours differ by up to 3 px in the width of a line.
                        _ => lim.max(4),
                    };
                    // Line 0's left edge is skipped: in 02-b stable's own cursor sits over the status icon and adds ink at x 0.
                    let tops = d[0].abs().max(d[1].abs()).max(if i == 0 && reg.name == "header text" { 0 } else { d[2].abs() });
                    rep.gate(format!("[{}] line {i} top, bottom, left", reg.name), tops as f64, lim as f64);
                    if right != i32::MAX {
                        rep.gate(format!("[{}] line {i} right", reg.name), d[3].abs() as f64, right as f64);
                    }
                }
                rep.note(format!("      stable y{}-{} x{}-{}  ours delta y0 {:+} y1 {:+} x0 {:+} x1 {:+}", b.y0, b.y1, b.x0, b.x1, d[0], d[1], d[2], d[3]));
            }
            let (md, bad) = region_diff(ours, stable, reg.rect);
            rep.note(format!("      pixels: mean {md:.1}, over-48 {bad:.1} %"));
        }
    } else {
        for (name, rect) in [("mods title", [0u32, 0, 1920, 130]), ("multiplier", [600, 150, 1300, 225]), ("icon grid", [480, 255, 1200, 640]), ("buttons", [440, 710, 1480, 925])] {
            let ink = |p: &Rgba<u8>| lum(p) > 60;
            let (lo, ls) = (ink_lines(ours, rect, &ink, 2), ink_lines(stable, rect, &ink, 2));
            rep.note(format!("  [{name}] lines: ours {} stable {}", lo.len(), ls.len()));
            for (a, b) in lo.iter().zip(&ls) {
                rep.note(format!("      stable y{}-{} x{}-{}  ours delta y0 {:+} y1 {:+} x0 {:+} x1 {:+}", b.y0, b.y1, b.x0, b.x1, a.y0 as i32 - b.y0 as i32, a.y1 as i32 - b.y1 as i32, a.x0 as i32 - b.x0 as i32, a.x1 as i32 - b.x1 as i32));
            }
            let (md, bad) = region_diff(ours, stable, rect);
            rep.note(format!("      pixels: mean {md:.1}, over-48 {bad:.1} %"));
        }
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

#[test]
fn stable_song_select_against_stable_captures() {
    let Some(dir) = captures() else {
        eprintln!("SKIPPED: the captures of real stable are not there (.assets/stable-ref/*.png, or OSU_RS_STABLE_CAPTURES): this compare needs the owner's own screenshots");
        return;
    };
    let Some(songs) = stable_songs() else {
        eprintln!("SKIPPED: no stable Songs folder (%LOCALAPPDATA%\\osu!\\Songs, or OSU_RS_STABLE_COMPARE_SONGS): the captures show the maps of that folder");
        return;
    };
    let Some(mut lab) = lab(&songs) else {
        eprintln!("SKIPPED: no GPU adapter for an offscreen render");
        return;
    };
    // The captures use stable's default skin: the menu's pictures must come from it, not from the player's own selected skin.
    osu_app::ui_assets::set_skin_choice_for_tests(dir.parent().unwrap().join("stable-skin").to_string_lossy().into_owned());
    let out = std::env::var_os("OSU_RS_COMPARE_OUT").map(PathBuf::from);
    let mut over = Vec::new();
    for shot in SHOTS {
        let ours = render(&mut lab, shot);
        let stable = load(&dir.join(shot.file));
        assert_eq!((stable.width(), stable.height()), (W, H), "{}", shot.file);
        if let Some(o) = &out {
            std::fs::create_dir_all(o).unwrap();
            ours.save(o.join(format!("ours-{}", shot.file))).unwrap();
            diff_picture(&ours, &stable).save(o.join(format!("diff-{}", shot.file))).unwrap();
        }
        let rep = compare(shot, &ours, &stable);
        println!("{}", rep.lines.join("\n"));
        over.extend(rep.gates.into_iter().filter(|(_, v, l)| v > l).map(|(n, v, l)| format!("{} {n}: {v:.2} > {l:.2}", shot.file)));
    }
    for &(file, region) in DECEMBER {
        let path = dir.join("2026-12-14").join(file);
        if !path.is_file() {
            eprintln!("SKIPPED: missing {}", path.display());
            continue;
        }
        let wave = file.starts_with("17") || file.starts_with("31");
        let shot = Shot {
            file,
            set: if wave { "Wave Island" } else { "My life is for you" },
            version: if wave { "Easy" } else { "how2miss' Easy" },
            mouse: if file.starts_with("16") { [1870.0, 54.0] } else { [760.0, 540.0] },
            overlay: false,
            mods: &[],
        };
        let ours = render(&mut lab, &shot);
        let stable = load(&path);
        assert_eq!(stable.dimensions(), (W, H));
        // Require the same number of visible actions, sort labels and header lines.
        // All pixels still contribute to both error measurements, including offline omissions.
        let features = |img: &RgbaImage| match &file[..2] {
            "15" => ink_lines(img, region, &|p| lum(p) > 190, 1),
            "16" => ink_lines(img, [500, 200, 580, 910], &|p| lum(p) > 55, 60),
            "18" | "19" => ink_lines(img, [1120, 118, 1400, 835], &|p| p[0].min(p[1]).min(p[2]) > 190, 1),
            _ => Vec::new(),
        };
        let (actual, expected) = (features(&ours), features(&stable));
        if !expected.is_empty() {
            assert_eq!(actual.len(), expected.len(), "{file}: {actual:?} against {expected:?}");
            println!("{file} vertical spans (ours, stable) {:?}", actual.iter().zip(expected).map(|(a,b)| ((a.y0,a.y1),(b.y0,b.y1))).collect::<Vec<_>>());
        }
        let (full, bad) = region_diff(&ours, &stable, [0, 0, W, H]);
        let (local, local_bad) = region_diff(&ours, &stable, region);
        println!("{file} frame {full:.2} ({bad:.2}% >48), region {local:.2} ({local_bad:.2}% >48)");
        if let Some(o) = &out {
            ours.save(o.join(format!("ours-{file}"))).unwrap();
            diff_picture(&ours, &stable).save(o.join(format!("diff-{file}"))).unwrap();
        }
    }
    assert!(over.is_empty(), "the stable song select drifted from the captures:\n{}", over.join("\n"));
}

/// The planted faults: each change of a picture of ours that the compare must catch. Runs on stable's own picture as "ours" with the
/// fault applied, so it needs the captures but no GPU and no Songs folder.
#[test]
fn the_compare_catches_planted_faults() {
    let Some(dir) = captures() else {
        eprintln!("SKIPPED: the captures of real stable are not there (.assets/stable-ref/*.png)");
        return;
    };
    let shot = &SHOTS[1];
    let stable = load(&dir.join(shot.file));
    let over = |r: &Report| r.gates.iter().filter(|(_, v, l)| v > l).count();
    // Stable against itself passes every gate.
    assert_eq!(over(&compare(shot, &stable, &stable)), 0, "the compare fails stable against stable");
    // 1. The header text 4 px lower.
    let mut low = stable.clone();
    for y in (0..130u32).rev() {
        for x in 0..700 {
            let p = *stable.get_pixel(x, y.saturating_sub(4));
            low.put_pixel(x, y, p);
        }
    }
    assert!(over(&compare(shot, &low, &stable)) > 0, "header text 4 px low went unseen");
    // 2. The back button 6 px to the right.
    let mut right = stable.clone();
    for y in 990..1065 {
        for x in (6..135).rev() {
            right.put_pixel(x, y, *stable.get_pixel(x - 6, y));
        }
    }
    assert!(over(&compare(shot, &right, &stable)) > 0, "back button 6 px right went unseen");
    // 3. The picture behind the list undimmed (1.7 times as bright).
    let mut bright = stable.clone();
    for y in 300..940 {
        for x in 0..1000 {
            let p = bright.get_pixel_mut(x, y);
            for c in 0..3 {
                p[c] = (p[c] as f32 * 1.7).min(255.0) as u8;
            }
        }
    }
    assert!(over(&compare(shot, &bright, &stable)) > 0, "an undimmed picture went unseen");
}

/// The skins of the 2026-12-15 captures: `(capture folder, skin folder)`. `default` is stable's default skin
/// (`.assets/stable-skin`); the rest are the owner's skins copied to `.assets/stable-skins/<name>`.
pub(super) fn skin_captures() -> Vec<(PathBuf, PathBuf)> {
    let root = super::common::root().join(".assets");
    let caps = root.join("stable-ref/2026-12-15");
    let Ok(rd) = std::fs::read_dir(&caps) else { return Vec::new() };
    let mut v: Vec<(PathBuf, PathBuf)> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| {
            let name = e.file_name();
            let skin = if name == "default" { root.join("stable-skin") } else { root.join("stable-skins").join(&name) };
            skin.is_dir().then(|| (e.path(), skin))
        })
        .collect();
    v.sort();
    v
}

/// Song select and mod select with each of the owner's skins, against real stable with the same skin (2026-12-15:
/// `<skin>/1-song-select.png`, search "wave", Wave Island [Easy]; `<skin>/2-mods.png`, F1 with no mods). Prints the
/// whole-frame and feature means; `OSU_RS_COMPARE_OUT` gets ours and a difference picture per skin.
#[test]
fn stable_song_select_with_each_skin() {
    let skins = skin_captures();
    if skins.is_empty() {
        eprintln!("SKIPPED: no per-skin captures (.assets/stable-ref/2026-12-15/<skin>) with their skin folders");
        return;
    }
    let Some(songs) = stable_songs() else {
        eprintln!("SKIPPED: no stable Songs folder (OSU_RS_STABLE_COMPARE_SONGS)");
        return;
    };
    let Some(mut lab) = lab(&songs) else {
        eprintln!("SKIPPED: no GPU adapter for an offscreen render");
        return;
    };
    let out = std::env::var_os("OSU_RS_COMPARE_OUT").map(PathBuf::from);
    for (caps, skin) in &skins {
        osu_app::ui_assets::set_skin_choice_for_tests(skin.to_string_lossy().into_owned());
        let name = caps.file_name().unwrap().to_string_lossy().into_owned();
        for (file, overlay, region) in [("1-song-select.png", false, [1040, 114, 1920, 953]), ("2-mods.png", true, [440, 160, 1480, 920])] {
            let shot = Shot { file: if overlay { "skin-2-mods" } else { "skin-1-song-select" }, set: "Wave Island", version: "Easy", mouse: [760.0, 540.0], overlay, mods: &[] };
            let ours = render(&mut lab, &shot);
            let stable = load(&caps.join(file));
            assert_eq!(stable.dimensions(), (W, H), "{name}/{file}");
            let (full, bad) = region_diff(&ours, &stable, [0, 0, W, H]);
            let (local, local_bad) = region_diff(&ours, &stable, region);
            println!("SKIN {name} {file}: frame {full:.2} ({bad:.2}% >48), feature {local:.2} ({local_bad:.2}% >48)");
            if let Some(o) = &out {
                let o = o.join(&name);
                std::fs::create_dir_all(&o).unwrap();
                ours.save(o.join(format!("ours-{file}"))).unwrap();
                diff_picture(&ours, &stable).save(o.join(format!("diff-{file}"))).unwrap();
            }
        }
    }
}
