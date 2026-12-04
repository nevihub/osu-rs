//! Frame time of a play-like slider stream with and without `Renderer::prewarm_sliders`, offscreen.
//! `cargo run --release -p osu-render --example prewarm [-- sliders]`
//! A new slider enters every 4 frames and six are on screen; cold, each new slider tessellates and uploads its mesh in
//! the frame it first shows. Prints the median, p99 and worst `render` CPU time over the stream.

use osu_render::{rgb8, RenderConfig, Renderer, Scene, SliderId};

fn path(i: usize) -> Vec<[f32; 2]> {
    // A wiggly path of 120 points, 300-400 osu pixels long.
    let (cx, cy) = (60.0 + (i * 37 % 380) as f32, 60.0 + (i * 53 % 260) as f32);
    (0..120).map(|k| [cx + k as f32 * 3.0, cy + (k as f32 * 0.15 + i as f32).sin() * 40.0]).collect()
}

/// (render times of frames where a slider shows for the first time, the other frames, meshes built)
fn run(prewarm: bool, n: usize) -> (Vec<f64>, Vec<f64>, usize) {
    let mut r = pollster::block_on(Renderer::new_offscreen(1920, 1080, RenderConfig::default())).expect("renderer");
    let paths: Vec<_> = (0..n).map(path).collect();
    let t = std::time::Instant::now();
    if prewarm {
        r.prewarm_sliders(paths.iter().enumerate().map(|(i, p)| (SliderId(i as u64), p.as_slice())));
        println!("prewarm of {n} sliders took {:?}", t.elapsed());
    }
    // A few frames to warm the pipelines (not slider meshes of the stream).
    let mut s = Scene::new();
    s.disc([100.0, 100.0], 30.0, [1.0; 4], [1.0; 4], osu_render::Blend::Alpha);
    for _ in 0..30 {
        r.render(&s).unwrap();
    }
    r.wait_idle();
    let (mut new_frames, mut other) = (Vec::new(), Vec::new());
    let mut seen = std::collections::HashSet::new();
    for f in 0..n * 4 {
        s.clear();
        let head = f / 4;
        for (i, path) in paths.iter().enumerate().take(head + 1).skip(head.saturating_sub(5)) {
            let id = SliderId(i as u64);
            // The first time an id is drawn the app passes its points; later frames pass none.
            if seen.insert(i) {
                s.slider_body(id, path, 30.0, rgb8(255, 255, 255), rgb8(40, 80, 200), 0.15, 1.0, 0.0, 1.0);
            } else {
                s.slider_body_cached(id, 30.0, rgb8(255, 255, 255), rgb8(40, 80, 200), 0.15, 1.0, 0.0, 1.0);
            }
        }
        let st = r.render(&s).unwrap();
        // The frame right after a `wait_idle` is slow whatever it draws (device cleanup): left out.
        if f % 16 != 0 {
            let v = st.cpu_time.as_secs_f64() * 1e6;
            if f % 4 == 0 { new_frames.push(v) } else { other.push(v) }
        }
        if f % 16 == 15 {
            r.wait_idle();
        }
    }
    (new_frames, other, r.meshes_built() as usize)
}

fn main() {
    let n: usize = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(300);
    let stat = |t: &mut Vec<f64>| {
        t.sort_by(|a, b| a.partial_cmp(b).unwrap());
        format!("p50 {:.0} us, p99 {:.0} us, worst {:.0} us", t[(t.len() - 1) / 2], t[(t.len() - 1) * 99 / 100], t[t.len() - 1])
    };
    for prewarm in [false, true, false, true, false, true] {
        let (mut new_frames, mut other, built) = run(prewarm, n);
        println!("prewarm {prewarm:5}: first-draw frames ({}) {} | other frames ({}) {} | meshes built {built}", new_frames.len(), stat(&mut new_frames), other.len(), stat(&mut other));
    }
}
