//! On-screen text and bars, in window pixels.

use osu_render::{Align, Scene};

/// What the HUD shows besides the song.
pub struct HudInfo<'a> {
    pub title: &'a str,
    pub time_ms: f64,
    pub duration_ms: f64,
    pub rate: f64,
    pub paused: bool,
    pub fps: f32,
    pub frame_ms: f32,
    pub window: [f32; 2],
}

fn clock(ms: f64) -> (i64, i64, i64) {
    let sign = if ms < 0.0 { -1 } else { 1 };
    let s = (ms.abs() / 1000.0) as i64;
    (sign, s / 60, s % 60)
}

pub fn draw(scene: &mut Scene, h: &HudInfo) {
    use std::fmt::Write;
    let white = [1.0, 1.0, 1.0, 0.95];
    let dim = [0.8, 0.85, 1.0, 0.8];
    scene.text([14.0, 10.0], 18.0, white, Align::Left, h.title);
    scene.text([14.0, 34.0], 16.0, [1.0, 0.85, 0.4, 1.0], Align::Left, if h.paused { "watch mode  (paused)" } else { "watch mode" });

    let mut buf = String::with_capacity(48);
    let _ = write!(buf, "{:.2}x   {:.0} fps   {:.2} ms", h.rate, h.fps, h.frame_ms);
    scene.text([h.window[0] - 14.0, 10.0], 16.0, dim, Align::Right, &buf);

    let (w, hh) = (h.window[0], h.window[1]);
    let frac = if h.duration_ms > 0.0 { (h.time_ms / h.duration_ms).clamp(0.0, 1.0) } else { 0.0 } as f32;
    scene.rect([0.0, hh - 6.0], [w, 6.0], [1.0, 1.0, 1.0, 0.18]);
    scene.rect([0.0, hh - 6.0], [w * frac, 6.0], [0.45, 0.75, 1.0, 0.95]);
    buf.clear();
    let (s0, m0, sec0) = clock(h.time_ms);
    let (_, m1, sec1) = clock(h.duration_ms);
    let _ = write!(buf, "{}{}:{:02} / {}:{:02}", if s0 < 0 { "-" } else { "" }, m0, sec0, m1, sec1);
    scene.text([14.0, hh - 30.0], 15.0, dim, Align::Left, &buf);
    scene.text([w - 14.0, hh - 30.0], 13.0, [0.8, 0.85, 1.0, 0.55], Align::Right, "Space pause  Left/Right seek  [ ] rate  R restart  Esc quit");
}
