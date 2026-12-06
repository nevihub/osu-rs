//! Pixel check of the settings overlay (`osu_lazer::settings`) against lazer's own frames: the settled `SettingsPanel` of the oracle's `settings`
//! target at 1920x1080 over black (`ORACLE_ISOLATE=1`), compared by named region with `tools/ui-compare/ui_compare.py png`: region mean 2/255,
//! larger differences only within one pixel of an edge (docs/LAZER-PORT.md; never loosened here).
//!
//! Needs `reference/golden/ui/settings-iso/1080` (`crates/osu-lazer/check/capture_settings_iso.sh` makes it, with the oracle's atlas log),
//! `.assets/lazer`, python and a GPU adapter; skips (and says so) without them.
//!
//! The panel's buttons ("Open osu! folder", ...) draw a triangle background from lazer's shared random stream; the sections load on background
//! threads, so which draws they get differs from run to run (two fresh oracle runs differ by about 2200 pixels inside those buttons only).
//! They are not compared: the regions below are the parts that are the same in every oracle run.

use osu_lazer::settings::slice::{oracle_model, SettingsSlice, SliceConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn python() -> Option<&'static str> {
    ["python", "python3"].into_iter().find(|p| Command::new(p).arg("--version").output().is_ok_and(|o| o.status.success()))
}

/// lazer's texture atlases hold their pictures in the order the whole game asked for textures: the oracle's `ORACLE_ATLAS_LOG` (next to the
/// golden pixels) gives it (copied from `song_select_footer.rs`).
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

const TIMES: [f64; 2] = [1500.0, 3000.0];

fn check_pixels(regions: &[(&str, &str)]) {
    use osu_render::{RenderConfig, Renderer, Scene};
    use osu_ui::{EmitOptions, Emitter};
    let _one_at_a_time = crate::pixel_lock();
    let golden = root().join("reference/golden/ui/settings-iso/1080");
    let assets = root().join(".assets/lazer");
    let (Some(py), true) = (python(), golden.join("settings.json").exists()) else {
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
    let mut s = SettingsSlice::new(SliceConfig { width: 1920, height: 1080, snapshot_times: TIMES.to_vec(), assets, script: serde_json::Value::Null }, oracle_model());
    let out = std::env::temp_dir().join(format!("osu-lazer-settings-px-{}", std::process::id()));
    std::fs::create_dir_all(&out).expect("temp dir");
    let (mut scene, mut emitter) = (Scene::new(), Emitter::new());
    let mut t = 0.0;
    while t <= 3000.0 {
        s.step(t);
        if TIMES.contains(&t) {
            scene.clear();
            emitter.emit(&s.tree, &mut scene, EmitOptions { strict: true });
            renderer.render(&scene).expect("render");
            renderer.read_pixels().expect("pixels").save(out.join(format!("settings.t{t}.png"))).expect("save");
        }
        t += osu_lazer::settings::slice::STEP_MS;
    }
    s.write_document(&out.join("settings.json"), "settings").expect("write the dump");
    for (i, t) in TIMES.iter().enumerate() {
        let name = format!("settings.t{t}.png");
        let snap = i.to_string();
        let mut cmd = Command::new(py);
        cmd.arg("-I")
            .arg(root().join("tools/ui-compare/ui_compare.py"))
            .arg("png")
            .arg(golden.join(&name))
            .arg(out.join(&name))
            .arg("--dump")
            .arg(golden.join("settings.json"))
            .args(["--snap", &snap, "--mean-tol", "2", "-v", "--skip-whole", "--auto-depth", "0"]);
        for (region, path) in regions {
            let spec = if path.starts_with("@rect:") { path.trim_start_matches("@rect:").to_string() } else { format!("@path:{path}") };
            cmd.arg("--region").arg(format!("{region}={spec}"));
        }
        let o = cmd.output().expect("python runs");
        let text = String::from_utf8_lossy(&o.stdout).to_string() + &String::from_utf8_lossy(&o.stderr);
        let failed: Vec<&str> = text.lines().filter(|l| l.trim_start().starts_with("FAIL")).collect();
        if !failed.is_empty() && std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
            eprintln!("kept at {}", out.display());
        } else if !failed.is_empty() {
            let _ = std::fs::remove_dir_all(&out);
        }
        assert!(failed.is_empty(), "t={t}:\n{}\n{text}", failed.join("\n"));
        assert!(o.status.success() && text.lines().any(|l| l.trim() == "RESULT: PASS"), "t={t}: ui_compare.py {}:\n{text}", o.status);
        for (region, _) in regions {
            let prefix = format!("ok   {region} ");
            assert!(text.lines().any(|l| l.trim_start().starts_with(&prefix)), "t={t}: region {region} was not compared:\n{text}");
        }
    }
    if std::env::var_os("OSU_LAZER_KEEP_DUMPS").is_some() {
        eprintln!("kept at {}", out.display());
    } else {
        let _ = std::fs::remove_dir_all(out);
    }
}

#[test]
fn pixels_match_the_oracle() {
    const SECTION: &str = "0.0.3.0.0.0.0.0.0.1.0";
    // General is Quick Actions (buttons with a random triangle background: not compared), Language (its header, the dropdown and the two switches:
    // the whole subsection) and Installation
    let language_rect = "@rect:239,605,802,851".to_string();
    let (title, installation) = (format!("{SECTION}.0"), format!("{SECTION}.1.2.0"));
    // the note's own box (y 1040.6 to the window's bottom edge) starts inside the last pixel row of the button above it, whose random triangles are not
    // compared; its text starts at y 1046
    let note = "@rect:256,1042,771,1080".to_string();
    check_pixels(&[
        ("sidebar", "0.1"),
        ("header", "@rect:239,0,802,138"),
        ("search_icon", "0.0.3.0.0.3.0.2"),
        ("search_box", "@rect:280,146,771,195"),
        ("general_title", &title),
        ("language", &language_rect),
        ("installation_title", &installation),
        ("note", &note),
    ]);
}
