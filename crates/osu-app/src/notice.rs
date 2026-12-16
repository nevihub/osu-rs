//! A short message for the player on the menu: why a play did not start, or what was left out of it.

use osu_render::{Align, Scene};
use std::time::{Duration, Instant};

/// How long a message stays on screen.
pub const NOTICE_SHOWN: Duration = Duration::from_secs(8);

#[derive(Clone, Debug)]
pub struct Notice {
    pub text: String,
    since: Instant,
}

impl Notice {
    pub fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), since: Instant::now() }
    }

    pub fn expired(&self) -> bool {
        self.since.elapsed() >= NOTICE_SHOWN
    }

    /// Draws the message in the lower right corner of the window (window pixels, after the menu is built).
    pub fn draw(&self, scene: &mut Scene, w: f32, h: f32) {
        if self.expired() {
            return;
        }
        let age = self.since.elapsed().as_secs_f32();
        let fade = ((NOTICE_SHOWN.as_secs_f32() - age) / 1.0).clamp(0.0, 1.0);
        use crate::practice_ui::*;
        let scale = (w / 640.).min(h / 720.).max(0.01);
        let lines = crate::firstrun::wrap_to(&self.text, 46);
        let height = 32. + lines.len() as f32 * 23.;
        let scale = scale.min(h / (height + 68.));
        let width = 78. + (lines.iter().map(|s| s.chars().count()).max().unwrap_or(0) as f32 * 9.2).clamp(175., 430.);
        let rise = (1. - age / 0.22).max(0.).powi(3) * 18.;
        scene.set_window_space(true);
        let mut ui = Panel { scene, origin: [w - (width + 24.) * scale, h - (height + 32. - rise) * scale], scale };
        // lazer: SimpleNotification.cs SimpleNotification.load, info icon and green light.
        let tint = |mut c: [f32; 4]| {
            c[3] *= fade;
            c
        };
        ui.rounded([0., 0., width, height], 12., tint(PANEL));
        ui.rounded([14., height / 2. - 13., 26., 26.], 13., tint([0.58, 0.92, 0.71, 1.]));
        ui.label([27., height / 2., 20.], Align::Center, HEAD, 21., tint(INK), "i");
        for (i, line) in lines.iter().enumerate() {
            ui.label([54., 27.5 + i as f32 * 23., width - 70.], Align::Left, BODY, 19., tint(WHITE), line);
        }
        scene.set_window_space(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_draws_while_it_is_fresh() {
        let n = Notice::new("the map's audio does not decode: bad frame in song.mp3");
        let mut scene = Scene::new();
        n.draw(&mut scene, 1280.0, 720.0);
        assert!(!scene.is_empty());
        assert!(!n.expired());
    }
}
