//! The song select's footer (lazer's `ScreenFooter` with `FooterButtonMods`, `FooterButtonRandom` and `FooterButtonOptions`, ported on
//! `osu-ui`) against the oracle's `ui-tree song-select-footer` target: the footer of a `SoloSongSelect` under the game's `ScreenStackFooter`,
//! `linear.osu`, the mods of `--mods` selected.
//!
//! * tree: every node of the footer at 1920x1080, compared with `tools/ui-compare/ui_compare.py tree` against
//!   `reference/golden/ui/song-select-footer/<case>.json` (cases: no mods, ranked mods, an unranked mod, a mod count that overflows the
//!   display, a rate mod with its speed, difficulty adjust with one and two changed settings, a multiplier below one, autoplay).
//!   The frames from 300 ms on must match node for node with no difference at all (the footer's slide in ends at 500 ms: it is compared
//!   moving at 300 ms).
//!
//! The tests skip (and say so) when the goldens, `.assets/lazer` or python are missing.

use osu_lazer::song_select::footer_slice::{FooterSlice, SliceConfig, ORACLE_MAP};
use std::path::{Path, PathBuf};
use std::process::Command;

const TIMES: [f64; 5] = [0.0, 300.0, 600.0, 1000.0, 3000.0];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

fn compare(py: &str, golden: &Path, ours: &Path) -> String {
    let out = Command::new(py).arg("-I").arg(root().join("tools/ui-compare/ui_compare.py")).arg("tree").arg(golden).arg(ours).output().expect("python runs");
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    // exit 1 is "some nodes differ" (judged by the caller); a crash or a bad input is not
    assert!(out.status.code().is_some_and(|c| c <= 1) && !text.contains("Traceback"), "ui_compare.py failed ({}):\n{text}", out.status);
    text
}

fn check_case(case: &str, mods: &str) {
    let golden = root().join("reference/golden/ui/song-select-footer").join(format!("{case}.json"));
    let assets = root().join(".assets/lazer");
    let (Some(py), true) = (python(), golden.exists()) else {
        skipped!("python or {} is missing", golden.display());
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() {
        skipped!(".assets/lazer has no fonts");
        return;
    }
    let mut s = FooterSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: TIMES.to_vec(), assets, mods: mods.to_string(), map: ORACLE_MAP });
    s.run(3000.0);
    let out = std::env::temp_dir().join(format!("osu-lazer-song-select-footer-{}-{case}.json", std::process::id()));
    s.write_document(&out, "song-select-footer").expect("write the dump");
    let text = compare(py, &golden, &out);
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        eprintln!("{case}: dump kept at {}", out.display());
    } else {
        std::fs::remove_file(&out).ok();
    }
    let mut checked = 0;
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("tree t=") else { continue };
        let time: f64 = rest.split_whitespace().next().expect("time").parse().expect("time number");
        if time < 300.0 {
            continue;
        }
        assert!(!line.contains("FAIL"), "{case} t={time}:
{text}");
        checked += 1;
    }
    assert_eq!(checked, 4, "{case}: the frames from 300 ms on:\n{text}");
}

#[test]
fn no_mods() {
    check_case("nm", "");
}

#[test]
fn ranked_mods() {
    check_case("hddt", "HD+DT");
}

#[test]
fn unranked_mod_shows_the_badge_and_widens_the_button() {
    check_case("unranked", "HR+RX");
}

#[test]
fn many_mods_overflow_into_a_count() {
    check_case("overflow", "NF+HD+HR+FL+DT+SD");
}

#[test]
fn rate_mod_with_its_speed() {
    check_case("speed", "DT:SpeedChange=1.25+HD");
}

#[test]
fn difficulty_adjust_with_two_settings() {
    check_case("da", "DA:CircleSize=6;ApproachRate=9");
}

#[test]
fn difficulty_adjust_with_one_setting() {
    check_case("da1", "DA:CircleSize=6");
}

#[test]
fn multiplier_below_one() {
    check_case("lowmult", "EZ+NF");
}

#[test]
fn autoplay() {
    check_case("auto", "AT+SD");
}

// ---- pixels ----

/// lazer's texture atlases hold their pictures in the order the whole game asked for textures, which the slice cannot know: the oracle's
/// `ORACLE_ATLAS_LOG` (one line per `TextureAtlas.Add`, next to the golden pixels) gives it (see `pause_slice.rs`, which this is copied from).
fn feed_atlas_order(golden_dir: &Path) -> Option<()> {
    let text = std::fs::read_to_string(golden_dir.join("atlas.jsonl")).ok().or_else(|| {
        skipped!("{} has no atlas.jsonl", golden_dir.display());
        None
    })?;
    let rows: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).expect("atlas log line")).collect();
    for (kind, store) in [("fonts", osu_render::UiStore::Fonts), ("textures", osu_render::UiStore::Textures)] {
        let rows: Vec<&serde_json::Value> = rows.iter().filter(|r| r["store"] == kind && !r["page"].is_null()).collect();
        let entries: Vec<osu_render::UiScriptEntry> = rows
            .iter()
            .map(|r| osu_render::UiScriptEntry { name: r["name"].as_str().expect("name").to_string(), width: r["w"].as_u64().expect("w") as u32, height: r["h"].as_u64().expect("h") as u32 })
            .collect();
        let placed = osu_render::set_ui_atlas_script(store, &entries);
        let mut pages = std::collections::HashMap::new();
        for (r, p) in rows.iter().zip(&placed) {
            let (page, x, y) = p.expect("a picture of lazer's atlas fits a page");
            assert_eq!((x as u64, y as u64), (r["x"].as_u64().expect("x"), r["y"].as_u64().expect("y")), "place of {} in lazer's {kind} atlas", r["name"]);
            assert_eq!(*pages.entry(r["page"].as_u64().expect("page")).or_insert(page), page, "page of {} in lazer's {kind} atlas", r["name"]);
        }
    }
    Some(())
}

/// The footer alone over black against `reference/golden/ui/song-select-footer-iso/<case>` (the oracle run with `ORACLE_ISOLATE=1`), by region:
/// the whole frame, the buttons, the back button and the mods button's bar and badge. Mean 2/255 per region, larger differences only at edges
/// (`ui_compare.py png`, docs/LAZER-PORT.md). The slide in (until 500 ms) is not compared.
fn check_pixels(case: &str, mods: &str, regions: &[(&str, &str)]) {
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let _one_at_a_time = crate::pixel_lock();
    let golden = root().join("reference/golden/ui/song-select-footer-iso").join(case);
    let assets = root().join(".assets/lazer");
    let (Some(py), true) = (python(), golden.join("footer.json").exists()) else {
        skipped!("python or {} is missing", golden.display());
        return;
    };
    if !assets.join("Fonts.Torus.Torus-Regular.bin").exists() || feed_atlas_order(&golden).is_none() {
        return;
    }
    let Ok(mut renderer) = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig { background: [0.0, 0.0, 0.0, 1.0], ..Default::default() })) else {
        skipped!("no usable GPU adapter");
        return;
    };
    let mut s = FooterSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: TIMES.to_vec(), assets, mods: mods.to_string(), map: ORACLE_MAP });
    let out = std::env::temp_dir().join(format!("osu-lazer-song-select-footer-px-{}-{case}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let mut t = 0.0;
    while t <= 3000.0 {
        s.step(t);
        if TIMES.contains(&t) {
            scene.clear();
            emitter.emit(&s.tree, &mut scene, EmitOptions { strict: true });
            renderer.render(&scene).expect("render");
            renderer.read_pixels().expect("pixels").save(out.join(format!("footer.t{t}.png"))).expect("save");
        }
        t += osu_lazer::song_select::footer_slice::STEP_MS;
    }
    s.write_document(&out.join("footer.json"), "song-select-footer").expect("write the dump");
    for (i, t) in TIMES.iter().enumerate().filter(|(_, t)| **t >= 600.0) {
        let name = format!("footer.t{t}.png");
        let snap = i.to_string();
        let mut cmd = Command::new(py);
        cmd.arg("-I")
            .arg(root().join("tools/ui-compare/ui_compare.py"))
            .arg("png")
            .arg(golden.join(&name))
            .arg(out.join(&name))
            .arg("--dump")
            .arg(golden.join("footer.json"))
            .args(["--snap", &snap, "--mean-tol", "2", "-v"]);
        for (region, path) in regions {
            cmd.arg("--region").arg(format!("{region}=@path:{path}"));
        }
        let o = cmd.output().expect("python runs");
        let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
        let failed: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with("FAIL")).collect();
        assert!(failed.is_empty(), "{case} t={t}:\n{}\n{text}", failed.join("\n"));
        // exit status 0, a PASS result and an `ok` line for the whole frame and for every requested region
        assert!(o.status.success() && text.lines().any(|l| l.trim() == "RESULT: PASS"), "{case} t={t}: ui_compare.py {}:\n{text}", o.status);
        for name in std::iter::once("<whole frame>").chain(regions.iter().map(|(r, _)| *r)) {
            let prefix = format!("ok   {name} ");
            assert!(text.lines().any(|l| l.trim_start().starts_with(&prefix)), "{case} t={t}: region {name} was not compared:\n{text}");
        }
    }
    let _ = std::fs::remove_dir_all(out);
}

const BUTTONS: [(&str, &str); 4] = [("mods", "0.1.0.0.0.1.2"), ("random", "0.1.0.0.1.1.0"), ("options", "0.1.0.0.2.1.0"), ("back", "0.3")];

#[test]
fn pixels_no_mods() {
    check_pixels("nm", "", &BUTTONS);
}

#[test]
fn pixels_ranked_mods() {
    let mut regions = BUTTONS.to_vec();
    regions.push(("bar", "0.1.0.0.0.1.1"));
    check_pixels("hddt", "HD+DT", &regions);
}

#[test]
fn pixels_unranked_mod() {
    let mut regions = BUTTONS.to_vec();
    regions.extend([("bar", "0.1.0.0.0.1.1"), ("badge", "0.1.0.0.0.1.0")]);
    check_pixels("unranked", "HR+RX", &regions);
}

#[test]
fn pixels_overflow_count() {
    let mut regions = BUTTONS.to_vec();
    regions.push(("bar", "0.1.0.0.0.1.1"));
    check_pixels("overflow", "NF+HD+HR+FL+DT+SD", &regions);
}

#[test]
fn pixels_rate_mod_with_its_speed() {
    let mut regions = BUTTONS.to_vec();
    regions.extend([("bar", "0.1.0.0.0.1.1"), ("badge", "0.1.0.0.0.1.0")]);
    check_pixels("speed", "DT:SpeedChange=1.25+HD", &regions);
}

#[test]
fn pixels_difficulty_adjust_with_one_setting() {
    let mut regions = BUTTONS.to_vec();
    regions.extend([("bar", "0.1.0.0.0.1.1"), ("badge", "0.1.0.0.0.1.0")]);
    check_pixels("da1", "DA:CircleSize=6", &regions);
}
