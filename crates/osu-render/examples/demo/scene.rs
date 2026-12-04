//! Hand-made scenes shared by the demo and the benchmark.
#![allow(dead_code)]

use osu_render::{rgb8, Align, Approach, Judgement, Scene, SliderId};

const COMBO: [[f32; 4]; 4] = [rgb8(255, 102, 170), rgb8(102, 204, 255), rgb8(255, 204, 34), rgb8(140, 220, 90)];

/// Wavy open path from `a` to `b`.
fn wave(a: [f32; 2], b: [f32; 2], amp: f32, waves: f32, n: usize) -> Vec<[f32; 2]> {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = dx.hypot(dy);
    let (nx, ny) = (-dy / len, dx / len);
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            let o = (t * waves * std::f32::consts::TAU).sin() * amp * (t * std::f32::consts::PI).sin();
            [a[0] + dx * t + nx * o, a[1] + dy * t + ny * o]
        })
        .collect()
}

/// A path that crosses itself (figure of eight loop).
fn loop_path(c: [f32; 2], rx: f32, ry: f32, n: usize) -> Vec<[f32; 2]> {
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32 * std::f32::consts::TAU * 1.15;
            [c[0] + rx * t.sin(), c[1] + ry * (2.0 * t).sin() * 0.7 + ry * 0.2 * t.cos()]
        })
        .collect()
}

pub struct DemoPaths {
    pub list: Vec<Vec<[f32; 2]>>,
}

impl DemoPaths {
    pub fn new() -> Self {
        Self {
            list: vec![
                wave([60.0, 60.0], [250.0, 90.0], 30.0, 1.5, 60),
                loop_path([150.0, 240.0], 90.0, 60.0, 200),
                wave([300.0, 300.0], [470.0, 220.0], 25.0, 1.0, 50),
                // overlaps the one above on purpose
                wave([330.0, 220.0], [450.0, 340.0], 20.0, 1.0, 40),
                // a sharp zig-zag: wide turns exercise round joins
                vec![[330.0, 60.0], [400.0, 120.0], [340.0, 130.0], [430.0, 60.0], [480.0, 140.0]],
            ],
        }
    }
}

/// Every shape once, animated by `t` seconds. `cached` draws sliders without resending points.
pub fn demo_scene(scene: &mut Scene, paths: &DemoPaths, t: f32, cached: bool, mouse: [f32; 2], hud: &[String]) {
    scene.clear();
    let radius = 36.0;
    // Slider bodies. Slider 0 snakes in and out, slider 3 is half transparent over slider 2.
    let snake = (t * 0.5).fract();
    let specs: [(f32, f32, f32, usize); 5] = [
        (1.0, 0.0, (snake * 1.3).clamp(0.02, 1.0), 0),
        (1.0, 0.0, 1.0, 1),
        (1.0, 0.0, 1.0, 2),
        (0.5, 0.0, 1.0, 3),
        (1.0, (t * 0.3).fract() * 0.5, 1.0, 4),
    ];
    for (i, &(alpha, s, e, p)) in specs.iter().enumerate() {
        let id = SliderId(100 + i as u64);
        let c = COMBO[i % 4];
        if cached {
            scene.slider_body_cached(id, radius, c, alpha, s, e);
        } else {
            scene.slider_body(id, &paths.list[p], radius, c, alpha, s, e);
        }
    }
    // Spinner behind the circles on the right.
    scene.spinner([430.0, 330.0], t * 6.0, (t * 0.4).fract(), 0.9);

    // Hit circles with numbers and approach circles at several phases.
    for k in 0..8 {
        let x = 40.0 + k as f32 * 62.0;
        let phase = ((t * 0.7 + k as f32 * 0.13).fract()) * 1.0;
        let approach = Some(Approach { scale: 1.0 + 2.5 * (1.0 - phase), alpha: phase.min(1.0) });
        let n = [1, 2, 3, 9, 10, 42, 99, 123][k];
        scene.hit_circle([x, 370.0], 28.0, COMBO[k % 4], 0.4 + 0.6 * phase, n, approach);
    }
    scene.hit_circle([256.0, 192.0], radius, COMBO[1], 1.0, 7, Some(Approach { scale: 1.8, alpha: 0.8 }));

    // Slider ball, follow circle, ticks and reverse arrow on slider 2.
    let p = &paths.list[2];
    let idx = ((t * 0.8).fract() * (p.len() - 1) as f32) as usize;
    let b = p[idx];
    for q in (6..p.len() - 6).step_by(10) {
        scene.slider_tick(p[q], 4.0, 0.9);
    }
    scene.reverse_arrow(p[p.len() - 1], 0.4, 14.0, 1.0);
    scene.hit_circle(p[0], radius, COMBO[2], 1.0, 5, None);
    scene.follow_circle(b, radius * 2.0, 0.8);
    scene.slider_ball(b, radius * 0.95, 1.0);
    scene.reverse_arrow([60.0, 60.0], std::f32::consts::PI, 14.0, 0.8);

    // Judgements.
    let a = (t * 0.9).fract();
    scene.judgement([100.0, 140.0], Judgement::Great, 1.0 - a);
    scene.judgement([180.0, 140.0], Judgement::Ok, 1.0 - a * 0.5);
    scene.judgement([250.0, 140.0], Judgement::Meh, 1.0);
    scene.judgement([320.0, 140.0], Judgement::Miss, 1.0);

    // HUD: score, combo, progress bar and hit error bar.
    scene.text([16.0, 12.0], 34.0, [1.0, 1.0, 1.0, 1.0], Align::Left, "0123456");
    scene.text([16.0, 800.0], 40.0, [1.0, 1.0, 1.0, 1.0], Align::Left, "128x");
    scene.text([1264.0, 12.0], 30.0, [1.0, 1.0, 1.0, 1.0], Align::Right, "98.45%");
    scene.text([640.0, 12.0], 22.0, [0.8, 0.9, 1.0, 1.0], Align::Center, "centered text 0123456789");
    for (i, line) in hud.iter().enumerate() {
        scene.text([16.0, 60.0 + i as f32 * 20.0], 16.0, [1.0, 0.9, 0.4, 1.0], Align::Left, line);
    }
    scene.rect([440.0, 690.0], [400.0, 6.0], [1.0, 1.0, 1.0, 0.25]);
    scene.rect([440.0, 690.0], [400.0 * (t * 0.1).fract(), 6.0], [1.0, 1.0, 1.0, 0.9]);
    scene.rect([540.0, 700.0], [200.0, 14.0], [0.0, 0.0, 0.0, 0.5]);
    scene.rect([639.0, 696.0], [2.0, 22.0], [1.0, 1.0, 1.0, 1.0]);
    for k in 0..20 {
        let off = ((k as f32 * 2.3 + t).sin()) * 70.0;
        let c = if off.abs() < 20.0 { [0.4, 0.8, 1.0, 0.8] } else { [0.7, 0.9, 0.3, 0.8] };
        scene.rect([640.0 + off, 698.0], [2.0, 18.0], c);
    }

    // Cursor with trail (mouse position in playfield pixels).
    let trail: Vec<[f32; 3]> = (0..12)
        .map(|i| {
            let f = i as f32 / 12.0;
            [mouse[0] - (1.0 - f) * 40.0, mouse[1] + (1.0 - f) * 18.0, f * 0.8]
        })
        .collect();
    scene.cursor_trail(&trail, 8.0);
    scene.cursor(mouse, 12.0);
}

/// The busy frame of the brief: 200 circles with numbers and approach circles, 30 sliders, ~20 HUD items.
pub fn busy_scene(scene: &mut Scene, paths: &[Vec<[f32; 2]>], t: f32, cached: bool) {
    scene.clear();
    for (i, p) in paths.iter().enumerate() {
        let id = SliderId(1000 + i as u64);
        let (a, e) = (0.0, ((t * 0.3 + i as f32 * 0.1).fract()).max(0.1));
        let c = COMBO[i % 4];
        if cached {
            scene.slider_body_cached(id, 30.0, c, 0.9, a, e);
        } else {
            scene.slider_body(id, p, 30.0, c, 0.9, a, e);
        }
    }
    for i in 0..200 {
        let x = 20.0 + ((i * 37) % 480) as f32;
        let y = 20.0 + ((i * 53) % 340) as f32;
        let ph = ((t + i as f32 * 0.05).fract()).min(1.0);
        scene.hit_circle(
            [x, y],
            28.0,
            COMBO[i % 4],
            0.5 + 0.5 * ph,
            (i % 100 + 1) as u32,
            Some(Approach { scale: 1.0 + 2.0 * (1.0 - ph), alpha: ph }),
        );
    }
    for i in 0..10 {
        scene.slider_tick([50.0 + i as f32 * 40.0, 200.0], 4.0, 1.0);
        scene.judgement([50.0 + i as f32 * 40.0, 100.0], Judgement::Great, 1.0);
    }
    scene.text([16.0, 12.0], 34.0, [1.0; 4], Align::Left, "0123456");
    scene.text([16.0, 800.0], 40.0, [1.0; 4], Align::Left, "128x");
    scene.text([1264.0, 12.0], 30.0, [1.0; 4], Align::Right, "98.45%");
    for i in 0..10 {
        scene.rect([540.0 + i as f32 * 10.0, 700.0], [2.0, 18.0], [0.5, 0.9, 1.0, 0.8]);
    }
    scene.cursor([256.0, 192.0], 12.0);
}

pub fn busy_paths() -> Vec<Vec<[f32; 2]>> {
    (0..30)
        .map(|i| {
            let a = [30.0 + (i * 47 % 400) as f32, 30.0 + (i * 29 % 300) as f32];
            let b = [a[0] + 80.0, a[1] + 40.0 + (i % 5) as f32 * 10.0];
            wave(a, b, 20.0, 1.5, 60)
        })
        .collect()
}
