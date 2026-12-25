//! Practice targets on completed results. Timestamps come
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
    fn layout(&self, (w, h): (u32, u32), view: View) -> Layout {
        let scale = (w as f32 / 1280.).min(h as f32 / 720.);
        let n = self.targets.len().saturating_sub(self.first).min(PAGE);
        let arrows = self.targets.len() > PAGE;
        let (origin, extent) = match view {
            View::Stable => {
                let width = 152. + n as f32 * 102. + if arrows { 76. } else { 0. };
                ([(w as f32 - width * scale) * 0.5, h as f32 - 61. * scale], [width, 50.])
            }
            // Keep the score card, comparison panels and footer clear. Reserve
            // both rows on the last page so the paging controls never move.
            View::Lazer => {
                let width = if self.targets.len() == 1 { 164. } else { 236. };
                let height = if self.targets.len() > 2 { 118. } else { 80. };
                ([20. * scale, h as f32 * 0.052 + 10. * scale], [width, height])
            }
        };
        Layout { origin, scale, extent, n, arrows, view }
    }

    pub(crate) fn click(&mut self, size: (u32, u32), pos: [f32; 2], view: View) -> Option<Click> {
        if crate::edition::pure() {
            return None;
        }
        let layout = self.layout(size, view);
        let slot = layout.slot(pos)?;
        let n = layout.n;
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
    pub(crate) fn paint(&self, scene: &mut Scene, size: (u32, u32), pointer: [f32; 2], view: View) {
        if self.targets.is_empty() || crate::edition::pure() {
            return;
        }
        use crate::practice_ui::*;
        let layout = self.layout(size, view);
        let hover = layout.slot(pointer);
        let [w, h] = layout.extent;
        scene.set_window_space(true);
        let mut panel = Panel { scene, origin: layout.origin, scale: layout.scale };
        panel.rounded([0., 0., w, h], 14., INK);
        let title_y = match view {
            View::Lazer => 21.,
            View::Stable => 25.,
        };
        panel.label([78., title_y, 130.], Align::Center, HEAD, 19., LILAC, "Practise a miss");
        for (i, [x, y, width, height]) in layout.buttons() {
            let (label, enabled) = if i < layout.n {
                (self.targets[self.first + i].label.as_str(), true)
            } else if i == layout.n {
                ("<", self.first > 0)
            } else {
                (">", self.first + layout.n < self.targets.len())
            };
            let hot = enabled && hover == Some(i);
            let bg = if hot {
                PINK
            } else if i < layout.n {
                ROW
            } else {
                PANEL
            };
            let fg = if hot {
                INK
            } else if enabled {
                WHITE
            } else {
                [0.48, 0.41, 0.57, 1.]
            };
            panel.rounded([x, y, width, height], height * 0.5, bg);
            panel.label([x + width * 0.5, y + height * 0.5, width - 6.], Align::Center, HEAD, 18., fg, label);
        }
        scene.set_window_space(false);
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum View {
    Stable,
    Lazer,
}

struct Layout {
    view: View,
    origin: [f32; 2],
    extent: [f32; 2],
    scale: f32,
    n: usize,
    arrows: bool,
}

impl Layout {
    fn buttons(&self) -> impl Iterator<Item = (usize, [f32; 4])> + '_ {
        (0..self.n + if self.arrows { 2 } else { 0 }).map(|i| {
            let rect = match self.view {
                View::Stable if i < self.n => [149. + 102. * i as f32, 9., 96., 32.],
                View::Stable => [149. + 102. * self.n as f32 + 38. * (i - self.n) as f32, 9., 32., 32.],
                View::Lazer if i < self.n => {
                    let width = (self.extent[0] - 20. - 6.) * 0.5;
                    let x = 10. + (i % 2) as f32 * (width + 6.);
                    let y = 38. + (i / 2) as f32 * 38.;
                    [x, y, if self.n == 1 && !self.arrows { self.extent[0] - 20. } else { width }, 32.]
                }
                View::Lazer => [158. + 36. * (i - self.n) as f32, 5., 32., 32.],
            };
            (i, rect)
        })
    }

    fn slot(&self, [px, py]: [f32; 2]) -> Option<usize> {
        if self.scale <= 0. {
            return None;
        }
        let x = (px - self.origin[0]) / self.scale;
        let y = (py - self.origin[1]) / self.scale;
        self.buttons()
            .find_map(|(i, [left, top, w, h])| ((left..left + w).contains(&x) && (top..top + h).contains(&y)).then_some(i))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_miss_and_paging_work_across_view_sizes() {
        for size in [(1280, 720), (1920, 1080), (800, 600), (3440, 1440)] {
            for view in [View::Lazer, View::Stable] {
                let centre = |picker: &MissPicker, i: usize| {
                    let l = picker.layout(size, view);
                    let [x, y, w, h] = l.buttons().nth(i).unwrap().1;
                    [l.origin[0] + (x + w / 2.) * l.scale, l.origin[1] + (y + h / 2.) * l.scale]
                };
                let mut picker = MissPicker::new([1000.].into_iter(), 1000., 1000., 1000.);
                assert_eq!(picker.click(size, centre(&picker, 0), view), Some(Click::Practise((1000., 1001.))));
                let mut picker = MissPicker::new((1..=5).map(|i| 1000. * i as f64), 1000., 5000., 5000.);
                let l = picker.layout(size, view);
                if matches!(view, View::Lazer) {
                    assert!(l.origin[1] > size.1 as f32 * 0.052);
                    assert!(l.origin[0] + l.extent[0] * l.scale < size.0 as f32 * 0.30);
                    assert!(l.origin[1] + l.extent[1] * l.scale < size.1 as f32 * 0.25);
                    assert_eq!(picker.click(size, [size.0 as f32 / 2., size.1 as f32 - 36. * l.scale], view), None);
                }
                let prev = centre(&picker, 4);
                assert_eq!(picker.click(size, centre(&picker, 5), view), Some(Click::Page));
                if matches!(view, View::Lazer) {
                    assert_eq!(prev, centre(&picker, 1));
                }
                assert_eq!(picker.click(size, centre(&picker, 0), view), Some(Click::Practise((3000., 5001.))));
                assert_eq!(picker.click(size, centre(&picker, 1), view), Some(Click::Page));
                assert_eq!(picker.first, 0);
            }
        }
    }
}
