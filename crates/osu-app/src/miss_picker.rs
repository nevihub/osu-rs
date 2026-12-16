//! A compact row of practice targets on completed results. Timestamps come
//! from the judged objects, never inferred from gaps between successful hits.
use crate::input::Judging;
use osu_core::PlayableBeatmap;
use osu_render::{Align, Scene};

const PAGE: usize = 4;
#[derive(Clone, Debug, Default)]
pub struct MissPicker {
    targets: Vec<Target>,
    pub(crate) setup: Option<(osu_core::Mods, crate::mod_extras::ModExtras)>,
    first: usize,
}
#[derive(Clone, Debug)]
struct Target {
    range: (f64, f64),
    label: String,
}
#[derive(Debug, PartialEq)]
pub(crate) enum Click {
    Page,
    Practise((f64, f64)),
}

impl MissPicker {
    pub(crate) fn from_play(map: &PlayableBeatmap, judge: &dyn Judging) -> Self {
        let times = map.objects.iter().enumerate().filter_map(|(i, o)| {
            let hit = judge.result(i)?;
            (!hit.skipped && hit.kind == crate::skin::Judgement::Miss).then_some(o.start_time)
        });
        let Some(first) = map.objects.first() else { return Self::default() };
        let last = map.objects.last().unwrap();
        Self::new(times, first.start_time, last.end_time, last.start_time)
    }
    pub(crate) fn from_judgements(map: &PlayableBeatmap, judgements: &[osu_judge::Judgement]) -> Self {
        let Some(first) = map.objects.first() else { return Self::default() };
        let last = map.objects.last().unwrap();
        let mut times: Vec<_> = judgements.iter().filter(|j| j.result == osu_judge::HitResult::Miss).map(|j| j.time).collect();
        times.sort_unstable_by(f64::total_cmp);
        times.dedup();
        Self::new(times.into_iter(), first.start_time, last.end_time, last.start_time)
    }
    fn new(times: impl Iterator<Item = f64>, start: f64, end: f64, last: f64) -> Self {
        let targets = times
            .map(|at| {
                let ms = at.round().max(0.) as u64;
                let label = format!("{}:{:02}.{:03}", ms / 60000, ms / 1000 % 60, ms % 1000);
                // Same lead and tail as F6. B is exclusive, including on a one-circle map.
                let mut b = (at + 1000.).min(end);
                if b == last {
                    b += 1.;
                }
                Target { label, range: ((at - 2000.).max(start), b) }
            })
            .collect();
        Self { targets, first: 0, setup: None }
    }
    fn layout(&self, (w, h): (u32, u32)) -> (f32, f32, f32, usize) {
        let k = (w as f32 / 1280.).min(h as f32 / 720.);
        let n = self.targets.len().saturating_sub(self.first).min(PAGE);
        let width = 152. + n as f32 * 102. + if self.targets.len() > PAGE { 76. } else { 0. };
        ((w as f32 - width * k) * 0.5, h as f32 - 55. * k, k, n)
    }
    fn slot(&self, size: (u32, u32), pos: [f32; 2]) -> Option<usize> {
        let (x, y, k, n) = self.layout(size);
        if k <= 0. || !(0.0..38.).contains(&((pos[1] - y) / k)) {
            return None;
        }
        let dx = (pos[0] - x) / k - 146.;
        if dx < 0. {
            return None;
        }
        let slot = (dx / 102.) as usize;
        if slot < n {
            return Some(slot);
        }
        let extra = dx - n as f32 * 102.;
        if self.targets.len() > PAGE && extra < 76. {
            return Some(n + usize::from(extra >= 38.));
        }
        None
    }
    pub(crate) fn click(&mut self, size: (u32, u32), pos: [f32; 2]) -> Option<Click> {
        let slot = self.slot(size, pos)?;
        let n = self.layout(size).3;
        if slot < n {
            return Some(Click::Practise(self.targets[self.first + slot].range));
        }
        if slot == n {
            self.first = self.first.saturating_sub(PAGE)
        } else if self.first + PAGE < self.targets.len() {
            self.first += PAGE
        }
        Some(Click::Page)
    }
    pub(crate) fn paint(&self, scene: &mut Scene, size: (u32, u32), pointer: [f32; 2]) {
        if self.targets.is_empty() {
            return;
        }
        let (x, y, k, n) = self.layout(size);
        let hover = self.slot(size, pointer);
        let arrows = self.targets.len() > PAGE;
        let width = 152. + n as f32 * 102. + if arrows { 76. } else { 0. };
        scene.set_window_space(true);
        use crate::practice_ui::*;
        let mut panel = Panel { scene, origin: [x, y], scale: k };
        panel.rounded([0., -6., width, 50.], 18., INK);
        panel.label([78., 19., 130.], Align::Center, HEAD, 19., LILAC, "Practise a miss");
        for i in 0..n + if arrows { 2 } else { 0 } {
            let (left, width, label, enabled) = if i < n {
                let target = &self.targets[self.first + i];
                (146. + i as f32 * 102., 102., target.label.as_str(), true)
            } else {
                let prev = i == n;
                (
                    146. + n as f32 * 102. + (i - n) as f32 * 38.,
                    38.,
                    if prev { "<" } else { ">" },
                    if prev { self.first > 0 } else { self.first + n < self.targets.len() },
                )
            };
            let hot = enabled && hover == Some(i);
            let centre = if hot { 17. } else { 19. };
            let bg = if hot {
                PINK
            } else if i < n {
                ROW
            } else {
                PANEL
            };
            panel.rounded([left + 3., centre - 16., width - 6., 32.], 16., bg);
            panel.label(
                [left + width / 2., centre, width - 12.],
                Align::Center,
                HEAD,
                18.,
                if hot {
                    INK
                } else if enabled {
                    WHITE
                } else {
                    [0.48, 0.41, 0.57, 1.]
                },
                label,
            );
        }
        scene.set_window_space(false);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_miss_and_paging_work_across_view_sizes() {
        for size in [(1280, 720), (1920, 1080), (800, 600)] {
            let mut picker = MissPicker::new([1000.].into_iter(), 1000., 1000., 1000.);
            let (x, y, k, _) = picker.layout(size);
            assert_eq!(picker.click(size, [x + 170. * k, y + 10. * k]), Some(Click::Practise((1000., 1001.))));
            assert!(picker.click(size, [x, y]).is_none());
            let mut picker = MissPicker::new((1..=5).map(|i| 1000. * i as f64), 1000., 5000., 5000.);
            let (x, y, k, _) = picker.layout(size);
            assert_eq!(picker.click(size, [x + 610. * k, y + 10. * k]), Some(Click::Page));
            let (x, y, k, _) = picker.layout(size);
            assert_eq!(picker.click(size, [x + 170. * k, y + 10. * k]), Some(Click::Practise((3000., 5001.))));
            assert_eq!(picker.click(size, [x + 260. * k, y + 10. * k]), Some(Click::Page));
            assert_eq!(picker.first, 0);
        }
    }
}
