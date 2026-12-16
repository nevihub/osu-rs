//! Two passes over the same physical distance. Keep report timestamps, not frame drain times.
use osu_render::Scene;
#[derive(Default)]
struct Sweep {
    counts: [f64; 2],
    shown: [f64; 2],
    last: Option<i64>,
    intervals: Vec<f64>,
    path: Vec<[f32; 2]>,
    clipped: bool,
}

impl Sweep {
    fn sample(&mut self, delta: [f32; 2], movement: [f32; 2], stamp: i64) {
        if delta == [0., 0.] {
            return;
        }
        if let Some(last) = self.last.replace(stamp)
            && self.intervals.len() < 32768
        {
            self.intervals.push((stamp - last).max(0) as f64 / crate::rawinput::qpc_ticks_per_ms());
        }
        let expected = crate::input_modes::scaled_delta(delta, crate::settings::cursor_sensitivity(), true);
        for i in 0..2 {
            self.counts[i] += f64::from(delta[i]);
            self.shown[i] += f64::from(movement[i]);
            self.clipped |= (expected[i] - movement[i]).abs() > 0.01;
        }
        let p = self.counts.map(|v| v as f32);
        if self.path.len() < 1024 && self.path.last().is_none_or(|q| (p[0] - q[0]).abs() + (p[1] - q[1]).abs() >= 2.) {
            self.path.push(p);
        }
    }
    fn describe(&self, axis: usize) -> String {
        let n = self.counts[axis].abs();
        if n < 1. {
            return "Waiting for movement".into();
        }
        let mut times = self.intervals.clone();
        times.sort_unstable_by(f64::total_cmp);
        let gaps = if times.is_empty() { "-".into() } else { format!("{:.2}/{:.2} ms", times[times.len() / 2], times[times.len() - 1]) };
        let gain = if self.clipped { "edge / reset".into() } else { format!("{:.3} px/unit", self.shown[axis].abs() / n) };
        format!("{n:.0} units   {gain}   {gaps}")
    }
    fn valid(&self, axis: usize) -> bool {
        self.counts[axis].abs() >= 20. && self.counts[1 - axis].abs() <= self.counts[axis].abs() * 0.2 && !self.clipped
    }
}
#[derive(Default)]
pub(in crate::app) struct Mouse {
    sweeps: [Sweep; 2],
    phase: usize,
}
impl Mouse {
    pub fn active(&self) -> bool {
        matches!(self.phase, 1 | 2)
    }
    pub fn advance(&mut self) {
        if !self.active() {
            *self = Self::default()
        }
        self.phase += 1;
    }
    pub fn record(&mut self, delta: Option<[f32; 2]>, before: Option<[f32; 2]>, after: [f32; 2], stamp: i64) {
        if !self.active() {
            return;
        }
        let s = &mut self.sweeps[self.phase - 1];
        match (delta, before) {
            (Some(d), Some(p)) => s.sample(d, [after[0] - p[0], after[1] - p[1]], stamp),
            _ => s.clipped = true,
        }
    }
    pub fn rows(&self) -> [String; 3] {
        let [x, y] = &self.sweeps;
        let hint = match self.phase {
            1 => "Move right a measured distance, then Ctrl+Y".into(),
            2 => "Move down the same distance, then Ctrl+Y".into(),
            3 if x.valid(0) && y.valid(1) => format!("X/Y {:.3} for equal travel  /  Ctrl+Y retry", x.counts[0].abs() / y.counts[1].abs()),
            3 => "Short, diagonal or clipped. Ctrl+Y to retry".into(),
            _ => "Ctrl+Y to start two equal ruler passes".into(),
        };
        [hint, x.describe(0), y.describe(1)]
    }
    pub fn paint(&self, scene: &mut Scene, origin: [f32; 2], width: f32) {
        let scale = self.sweeps.iter().flat_map(|s| s.path.iter().flatten()).fold(1f32, |a, b| a.max(b.abs()));
        for (i, s) in self.sweeps.iter().enumerate() {
            for &[x, y] in &s.path {
                let color = if i == 0 { [0.2, 0.9, 0.8, 1.] } else { [1., 0.6, 0.3, 1.] };
                scene.rect([origin[0] + x * width / scale, origin[1] + y * width / scale], [2., 2.], color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare_axes_and_reject_clipped_travel() {
        let mut m = Mouse::default();
        for d in [[120., 0.], [0., 100.]] {
            m.advance();
            m.record(Some(d), Some([0.; 2]), crate::input_modes::scaled_delta(d, crate::settings::cursor_sensitivity(), true), 1);
        }
        m.advance();
        assert!(m.rows()[0].contains("1.200"));
        m.advance();
        m.record(Some([100., 0.]), Some([0.; 2]), [0., 0.], 2);
        assert!(!m.sweeps[0].valid(0));
        assert!(m.sweeps[1].path.is_empty());
    }
}
