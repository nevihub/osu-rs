//! Picture proof: render map moments to PNG files with no window and no sound device.

use crate::app::BLACK;
use crate::args::Args;
use crate::frame::compose;
use crate::hud::HudInfo;
use crate::input::{InputFrame, WatchMode};
use crate::loader::Loaded;
use crate::playfield::{DrawCtx, Playfield};
use crate::skin::Assets;
use osu_render::{RenderConfig, Renderer, Scene};
use std::path::Path;

pub fn run(args: &Args, loaded: Loaded) -> Result<(), String> {
    let (w, h) = args.size;
    let mut r = pollster::block_on(Renderer::new_offscreen(w, h, RenderConfig { background: BLACK, ..Default::default() })).map_err(|e| e.to_string())?;
    println!("adapter: {}", r.adapter_name());
    let assets = Assets::load(&mut r);
    let judge = WatchMode::new(&loaded.map);
    let mut pf = Playfield::new(loaded.map);
    let ctx = DrawCtx { assets: &assets, judge: &judge };
    let mut scene = Scene::new();
    let input = InputFrame::default();

    let times: Vec<(f64, std::path::PathBuf)> = if let Some(dir) = &args.png_dir {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let mut v = Vec::new();
        let mut t = args.from;
        while t <= args.to + 1e-9 {
            v.push((t, dir.join(format!("frame_{:08.0}.png", t.max(0.0)))));
            t += args.step;
        }
        v
    } else {
        vec![(args.at, args.png.clone().ok_or("no --png")?)]
    };

    for (t, path) in times {
        let info = HudInfo {
            time_ms: t,
            rate: args.rate.unwrap_or(args.mods.rate),
            paused: false,
            fps: 0.0,
            frame_ms: 0.0,
            window: [w as f32, h as f32],
        };
        compose(&mut scene, &mut pf, t, &input, &info, &ctx);
        let stats = r.render(&scene).map_err(|e| e.to_string())?;
        save(&mut r, &path)?;
        println!("{}: t={t:.0} ms, {} draw calls, {} instances", path.display(), stats.draw_calls, stats.instances);
    }
    Ok(())
}

fn save(r: &mut Renderer, path: &Path) -> Result<(), String> {
    let img = r.read_pixels().map_err(|e| e.to_string())?;
    img.save(path).map_err(|e| format!("cannot save {}: {e}", path.display()))
}
