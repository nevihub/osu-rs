//! `slider_mesh_jobs` must be what the first draw of each slider hands the renderer: the same renderer mesh id (`renderer_mesh_id`) and
//! the same polyline, so a mesh made ahead of time is the one the draw finds. Plays `bezier_heavy.osu` with the autoplay on the oracle's
//! 4 ms clock and compares every slider body the emit walk reaches. No GPU needed. Skips (and says so) when the lazer assets or the
//! reference files are missing.

use osu_lazer::playfield::capture::{assets, root, Capture};
use osu_lazer::playfield::{renderer_mesh_id, slider_mesh_jobs};
use osu_render::Layout;
use osu_ui::emit::{PathDraw, ProgressDraw};
use osu_ui::*;
use std::collections::HashMap;

/// What a draw hands the renderer for a path, as `SceneSink::path` makes it.
#[derive(Default)]
struct Paths {
    layout: Option<Layout>,
    seen: HashMap<u64, Vec<[f32; 2]>>,
}

impl Sink for Paths {
    fn quad(&mut self, _: &osu_render::UiQuad) {}
    fn begin_masking(&mut self, _: &osu_render::CompositeMasking) {}
    fn end_masking(&mut self) {}
    fn text(&mut self, _: &[osu_render::SpriteTextPart], _: osu_render::Corners<[f32; 4]>, _: Option<(osu_render::Corners<[f32; 4]>, [f32; 2])>, _: osu_render::Blend) {}
    fn progress(&mut self, _: &ProgressDraw) {}
    fn path(&mut self, p: &PathDraw) {
        let points = p
            .full
            .iter()
            .map(|v| {
                let s = p.matrix.transform(*v - p.origin);
                p.layout.to_playfield([s.x, s.y])
            })
            .collect();
        self.layout = Some(p.layout);
        self.seen.insert(p.id, points);
    }
}

#[test]
fn slider_mesh_jobs_are_what_the_first_draw_makes() {
    if !assets().join("Fonts.Torus.Torus-Regular.bin").exists() || !root().join("reference/maps/bezier_heavy.osu").exists() || !root().join("reference/golden/bezier_heavy.NM.autoplay.json").exists() {
        eprintln!("SKIPPED: the lazer assets or the reference map are missing");
        return;
    }
    let mut cap = Capture::new("bezier_heavy", 1920, 1080);
    // the capture's playfield is made with base 0
    let jobs: HashMap<u64, Vec<[f32; 2]>> = slider_mesh_jobs(cap.playfield.objects(), 0).into_iter().collect();
    assert!(jobs.len() > 50, "bezier_heavy has sliders: {}", jobs.len());
    let mut emitter = Emitter::new();
    let mut checked = 0usize;
    let mut worst = 0.0f32;
    let mut sink = Paths::default();
    for _ in 0..4000 {
        cap.pass();
        cap.playfield.finish_frame(&mut cap.tree);
        sink.seen.clear();
        emitter.emit_cached_to(&cap.tree, &mut sink);
        for (raw, drawn) in &sink.seen {
            let job = jobs.get(raw).unwrap_or_else(|| panic!("a slider body is drawn with mesh id {raw} that no job has"));
            assert_eq!(job.len(), drawn.len(), "mesh id {raw}: point count");
            for (a, b) in job.iter().zip(drawn) {
                worst = worst.max((a[0] - b[0]).abs()).max((a[1] - b[1]).abs());
            }
            checked += 1;
        }
    }
    eprintln!("{checked} slider body draws checked, worst point difference {worst:.6} playfield px");
    assert!(checked > 100, "the test drew sliders ({checked})");
    assert!(worst < 1e-2, "worst point difference {worst}");
}

/// The id formula is the one the emit walk uses: with the jobs' meshes added to a renderer under `renderer_mesh_id`, drawing the
/// playfield builds no mesh. Needs a GPU adapter.
#[test]
fn prewarmed_meshes_are_found_by_the_draw() {
    if !assets().join("Fonts.Torus.Torus-Regular.bin").exists() || !root().join("reference/maps/bezier_heavy.osu").exists() || !root().join("reference/golden/bezier_heavy.NM.autoplay.json").exists() {
        eprintln!("SKIPPED: the lazer assets or the reference map are missing");
        return;
    }
    let (w, h) = (1920u32, 1080u32);
    let _one_at_a_time = crate::pixel_lock();
    let Ok(mut renderer) = pollster::block_on(osu_render::Renderer::new_offscreen(w, h, osu_render::RenderConfig::default())) else {
        eprintln!("SKIPPED: no GPU adapter");
        return;
    };
    let mut cap = Capture::new("bezier_heavy", w, h);
    let layout = Layout::for_window(w as f32, h as f32);
    let jobs = slider_mesh_jobs(cap.playfield.objects(), 0);
    let n = jobs.len();
    renderer.set_mesh_budget_mib(512);
    let added = renderer.add_slider_meshes(jobs.into_iter().map(|(id, pts)| (osu_render::SliderId(renderer_mesh_id(id, &layout)), osu_render::tessellate_slider(&pts))));
    assert_eq!(added, n);
    let built = renderer.meshes_built();
    let mut scene = osu_render::Scene::new();
    let mut emitter = Emitter::new();
    let mut drawn = 0;
    let mut sink = Paths::default();
    for _ in 0..3000 {
        cap.pass();
        cap.playfield.finish_frame(&mut cap.tree);
        scene.clear();
        emitter.emit(&cap.tree, &mut scene, EmitOptions::default());
        sink.seen.clear();
        emitter.emit_cached_to(&cap.tree, &mut sink);
        drawn += sink.seen.len();
        renderer.render(&scene).expect("render");
    }
    eprintln!("{drawn} slider body draws, {n} meshes added ahead, {} built while drawing", renderer.meshes_built() - built);
    assert!(drawn > 100);
    assert_eq!(renderer.meshes_built(), built, "a slider drawn found no prewarmed mesh: the mesh id of the draw differs from `renderer_mesh_id`");
}
