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

    /// Draws the message in a bar at the bottom of the window (window pixels, after the menu is built).
    pub fn draw(&self, scene: &mut Scene, w: f32, h: f32) {
        if self.expired() {
            return;
        }
        let age = self.since.elapsed().as_secs_f32();
        let fade = ((NOTICE_SHOWN.as_secs_f32() - age) / 1.0).clamp(0.0, 1.0);
        let size = (h / 36.0).clamp(14.0, 26.0);
        // A long message is cut into lines of about as many letters as fit.
        let per_line = ((w * 0.9) / (size * 0.52)).max(20.0) as usize;
        let mut lines: Vec<String> = Vec::new();
        let mut line = String::new();
        for word in self.text.split_whitespace() {
            if !line.is_empty() && line.chars().count() + 1 + word.chars().count() > per_line {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(word);
        }
        if !line.is_empty() {
            lines.push(line);
        }
        let line_h = size * 1.3;
        let bar_h = line_h * lines.len() as f32 + size;
        let top = h - bar_h - size;
        scene.set_window_space(true);
        scene.rect([0.0, top], [w, bar_h], [0.35, 0.05, 0.05, 0.85 * fade]);
        for (i, l) in lines.iter().enumerate() {
            scene.text([w / 2.0, top + size * 0.5 + line_h * i as f32], size, [1.0, 1.0, 1.0, fade], Align::Center, l);
        }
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
