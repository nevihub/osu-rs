//! The same practice adjustments in both pause menus. Arrow keys still navigate.
use super::*;
use crate::practice_ui::{BODY, HEAD, LILAC, MUTED, PANEL, PINK, Panel, ROW, WHITE};
use osu_render::Align;

#[derive(Clone, Copy)]
pub(super) struct Controls {
    lazer: bool,
    rate: f64,
    ar: f32,
    cs: f32,
}

impl App {
    pub(super) fn pause_controls(&self) -> Option<Controls> {
        (!crate::edition::pure() && self.screen == PlayPhase::Pause
            && self.pause.flow.paused()
            && !self.pause.flow.waiting()
            && self.fail_at.is_none()
            && self.watch.replay.is_none()
            && !self.args.auto)
            .then_some(Controls {
                lazer: self.overlays.menus.is_some() && self.lazer_results(),
                rate: self.rate,
                ar: self.pf.map.difficulty.ar,
                cs: self.pf.map.difficulty.cs,
            })
    }

    pub(super) fn click_adjustment(&mut self, size: (u32, u32)) -> bool {
        let Some(controls) = self.pause_controls() else { return false };
        let Some((row, sign)) = hit(size, self.pointer, controls.lazer) else { return false };
        match row {
            0 => self.set_rate(((self.rate + f64::from(sign) * RATE_STEP) * 100.).round() / 100.),
            1 => self.nudge_difficulty(Knob::Ar, sign * DIFFICULTY_STEP),
            _ => self.nudge_difficulty(Knob::Cs, sign * DIFFICULTY_STEP),
        }
        true
    }
}

fn layout((w, h): (u32, u32), lazer: bool) -> ([f32; 2], f32) {
    let scale = (w as f32 / 1280.).min(h as f32 / 720.).max(0.01);
    // Lazer uses full-width action bars across the middle third of the screen.
    // Stable skins have a narrow central button stack with space on its left.
    let y = if lazer { 14. * scale } else { h as f32 * 0.5 - 108. * scale };
    ([28. * scale, y], scale)
}

fn buttons() -> impl Iterator<Item = (usize, f32, f32, f32)> {
    (0..3).flat_map(|row| [(-1., 150.), (1., 248.)].map(move |(sign, x)| (row, sign, x, 71. + row as f32 * 46.)))
}

fn hit(size: (u32, u32), at: [f32; 2], lazer: bool) -> Option<(usize, f32)> {
    let ([x, y], scale) = layout(size, lazer);
    buttons()
        .find(|&(_, _, cx, cy)| ((at[0] - x) / scale - cx).abs() <= 18. && ((at[1] - y) / scale - cy).abs() <= 18.)
        .map(|(row, sign, _, _)| (row, sign))
}

impl Controls {
    pub(super) fn paint(self, scene: &mut osu_render::Scene, size: (u32, u32), pointer: [f32; 2]) {
        let (origin, scale) = layout(size, self.lazer);
        let hover = hit(size, pointer, self.lazer);
        scene.set_window_space(true);
        let mut p = Panel { scene, origin, scale };
        p.rounded([0., 0., 282., 216.], 12., PANEL);
        p.label([16., 26., 250.], Align::Left, HEAD, 24., LILAC, "Practice");
        for (i, (name, value)) in [
            ("Speed", format!("{:.2}×", self.rate)),
            ("Approach rate", format!("{:.1}", self.ar)),
            ("Circle size", format!("{:.1}", self.cs)),
        ]
        .iter()
        .enumerate()
        {
            let y = 71. + i as f32 * 46.;
            p.label([16., y, 111.], Align::Left, BODY, 18., WHITE, name);
            p.label([199., y, 56.], Align::Center, HEAD, 19., WHITE, value);
        }
        for (row, sign, x, y) in buttons() {
            let hot = hover == Some((row, sign));
            p.rounded([x - 18., y - 18., 36., 36.], 8., if hot { PINK } else { ROW });
            p.rounded([x - 7., y - 1., 14., 2.], 1., WHITE);
            if sign > 0. {
                p.rounded([x - 1., y - 7., 2., 14.], 1., WHITE);
            }
        }
        p.label([16., 198., 250.], Align::Left, BODY, 14., MUTED, "Changes turn off score saving.");
        scene.set_window_space(false);
    }
}

#[test]
fn lazer_controls_clear_the_action_bars_and_hit_only_the_drawn_buttons() {
    for size in [(1920, 1080), (1280, 720), (1024, 768), (800, 600), (3440, 1440)] {
        let ([x, y], k) = layout(size, true);
        assert!(y + 216. * k < size.1 as f32 / 3.);
        for (row, sign, cx, cy) in buttons() {
            assert_eq!(hit(size, [x + cx * k, y + cy * k], true), Some((row, sign)));
            assert_eq!(hit(size, [x + cx * k, size.1 as f32 * 0.5 + (cy - 108.) * k], true), None);
        }
    }
}
