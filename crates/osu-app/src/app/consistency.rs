//! Local setup comparison and matched practice runs. Loop recall uses the regular practice seek.
use super::*;
use crate::input::SectionStats;
use history::{Attempt, Setup, Store};
use osu_render::Align;
mod history;
mod mouse;

#[derive(Default)]
pub(super) struct Consistency {
    store: Store,
    open: bool,
    pub(super) mouse: mouse::Mouse,
    refreshed: Option<Instant>,
    rows: Vec<(String, String)>,
    status: String,
    pub(super) valid: bool,
    last_frame: Option<Instant>,
    worst: f64,
    under: u64,
}

fn fingerprint(value: impl std::fmt::Debug) -> u64 {
    let bytes = md5::compute(format!("{value:?}"));
    u64::from_le_bytes(bytes.0[..8].try_into().unwrap())
}

fn differences<'a>(saved: &'a Setup, live: &'a Setup) -> Vec<(&'a str, &'a str, &'a str)> {
    live.iter()
        .filter_map(|(k, v)| {
            if k == "Map" || (k == "Map offset" && saved.get("Map") != live.get("Map")) {
                return None;
            }
            let old = saved.get(k).map_or("-", String::as_str);
            (old != v).then_some((k.as_str(), old, v.as_str()))
        })
        .collect()
}

impl App {
    fn manual_play(&self) -> bool {
        self.play
            && !self.args.auto
            && self.replay.is_none()
            && self.args.exit_after.is_none()
            && !self.mods.assist.relax
            && !self.mods.assist.autopilot
    }

    fn drill_key(&self) -> String {
        let mut mods = self.mods;
        mods.rate = self.rate;
        format!("{}-{:016x}", self.md5, fingerprint((mods, self.args.extras, self.pitch_kept, crate::settings::stable_rules())))
    }

    fn setup_snapshot(&self, a: &osu_audio::AudioStats) -> Setup {
        let mut s = Setup::new();
        s.insert("Refresh".into(), "Unknown".into());
        s.insert("Mouse buttons".into(), if self.mouse_buttons { "On" } else { "Off" }.into());
        let input = match (crate::settings::raw_input(), self.raw_mode_active(), self.sens.raw_thread_active) {
            (false, ..) => "System cursor",
            (true, false, _) => "Relative unavailable",
            (_, true, true) => "Raw Input",
            _ => "Relative (winit)",
        };
        s.insert("Input".into(), input.into());
        s.insert("Sensitivity".into(), format!("{:.4}", crate::settings::cursor_sensitivity()));
        s.insert("Display".into(), format!("{:?}", crate::settings::display_mode()));
        if let Some(w) = &self.window {
            let size = w.inner_size();
            s.insert("Size".into(), format!("{} x {}", size.width, size.height));
            if let Some(hz) = w.current_monitor().and_then(|m| m.refresh_rate_millihertz()) {
                s.insert("Refresh".into(), format!("{:.2} Hz", hz as f64 / 1000.));
            }
        }
        if let Some(r) = &self.renderer {
            s.insert("Renderer".into(), format!("{:?}", r.backend()));
        }
        s.insert("Limiter".into(), crate::settings::frame_limit().label());
        s.insert("Device".into(), a.device_name.clone());
        s.insert("Output".into(), format!("{:?}", a.output_path));
        s.insert("Buffer".into(), format!("{} frames / {} Hz", a.buffer_frames, a.sample_rate));
        s.insert("Period".into(), format!("{} frames", a.period_frames));
        s.insert(
            "Global offset".into(),
            format!("{:+.2} ms", self.offsets.fixed_ms - self.platform_offset_ms - offsets::tempo_offset_ms(self.rate, self.pitch_kept)),
        );
        s.insert("Extra offset".into(), format!("{:+.2} ms", self.offsets.extra_ms));
        s.insert("Map".into(), self.md5.clone());
        s.insert("Map offset".into(), format!("{:+.2} ms", self.offsets.beatmap_ms));
        s
    }

    pub(super) fn init_consistency(&mut self) {
        if self.args.exit_after.is_some() {
            return;
        }
        if let Some(path) = crate::settings::file_path() {
            self.checks.store = Store::open(path.with_extension("practice-v1.json"));
        }
        self.checks.valid = self.args.start_at.is_none();
        if self.section.range().is_some() {
            self.checks.under = self.audio.stats().underruns;
        }
        if self.manual_play()
            && let Some(saved) = &self.checks.store.book.setup
        {
            let audio = self.audio.stats();
            self.checks.under = audio.underruns;
            let live = self.setup_snapshot(&audio);
            let changes = differences(saved, &live);
            if let Some((key, ..)) = changes.first() {
                self.notify(format!("Setup changed ({})  {}  /  Ctrl+J for details", changes.len(), key));
            }
        }
    }

    pub(super) fn consistency_key(&mut self, code: KeyCode, repeat: bool) -> bool {
        if !self.ctrl || !self.manual_play() {
            return false;
        }
        if code == KeyCode::KeyJ {
            if !repeat {
                self.checks.open = !self.checks.open;
                self.checks.refreshed = None;
                self.checks.mouse = Default::default();
            }
            return true;
        }
        if !self.checks.open || !matches!(code, KeyCode::KeyK | KeyCode::KeyY | KeyCode::KeyL | KeyCode::KeyG | KeyCode::KeyT) {
            return false;
        }
        if repeat {
            return true;
        }
        self.checks.refreshed = None;
        let key = self.drill_key();
        let range = self.section.range();
        match code {
            KeyCode::KeyK => {
                let a = self.audio.stats();
                self.checks.under = a.underruns;
                self.checks.valid = false;
                self.checks.store.book.paused = false;
                self.checks.store.book.setup = Some(self.setup_snapshot(&a));
                self.checks.store.save();
                self.checks.status = "Setup saved. Begin a fresh attempt.".into();
            }
            KeyCode::KeyT => {
                if self.checks.store.book.setup.is_some() {
                    self.checks.store.book.paused = !self.checks.store.book.paused;
                    self.checks.valid = false;
                    self.checks.store.save();
                    self.checks.status =
                        if self.checks.store.book.paused { "Tracking paused" } else { "Tracking on for the next fresh attempt" }.into();
                } else {
                    self.checks.status = "Save a reference with Ctrl+K first".into()
                }
            }
            KeyCode::KeyY => {
                if self.raw_mode_active() && !self.paused && self.screen == PlayPhase::Play {
                    self.checks.mouse.advance();
                    self.checks.valid = false;
                    self.checks.status = "Use short passes away from screen edges".into();
                } else {
                    self.checks.status = "Resume with high precision mouse enabled".into()
                }
            }
            KeyCode::KeyL => {
                if let Some(d) = self.checks.store.book.drills.iter_mut().find(|d| d.key == key && d.range == range) {
                    d.pinned.clone_from(&d.recent);
                    if self.checks.store.book.tracking() {
                        self.checks.store.save();
                        self.checks.status = "Pinned the recent attempts as your baseline".into();
                    } else {
                        self.checks.status = "Pinned for this play".into();
                    }
                } else {
                    self.checks.status = "Complete a fresh loop or map first".into()
                }
            }
            KeyCode::KeyG => {
                if let Some((a, b)) = self.checks.store.book.drills.iter().filter(|d| d.key == key).find_map(|d| d.range) {
                    let section = SectionLoop::from_points(a, b);
                    if self.screen == PlayPhase::Play && self.fail_at.is_none() && self.seek_to(section.target(a, self.lead_in)) {
                        self.section = section;
                        self.judge.set_section(Some((a, b)));
                        self.checks.begin(&self.audio);
                        self.checks.status = "Recalled the last matching loop".into();
                    } else {
                        self.checks.status = "Could not restart the loop".into()
                    }
                } else {
                    self.checks.status = "No loop saved with these mods and rate".into()
                }
            }
            _ => unreachable!(),
        }
        true
    }

    pub(super) fn record_complete_map(&mut self, s: &crate::input::Summary) {
        // The full summary uses map milliseconds. SectionAcc already reports real ms.
        // A rate change invalidates a run until the next restart or section boundary.
        let stats = SectionStats {
            accuracy: s.accuracy,
            misses: s.miss,
            judged: s.great + s.ok + s.meh + s.miss,
            unstable_rate: s.unstable_rate,
            mean_error_ms: s.mean_error_ms.map(|error| error / self.rate),
        };
        self.record_attempt(stats, self.checks.valid);
    }

    pub(super) fn record_attempt(&mut self, s: SectionStats, valid: bool) -> Option<String> {
        // A practice loop always has a session comparison. Persistence and full maps
        // require a saved reference, and the explicit tracking pause wins over both.
        let range = self.section.range();
        let persist = self.checks.store.book.tracking();
        if valid
            && s.judged > 0
            && self.manual_play()
            && (persist || range.is_some() && !self.checks.store.book.paused)
            && !self.checks.mouse.active()
        {
            let a = self.audio.stats();
            let run =
                Attempt::new(s, fingerprint(self.setup_snapshot(&a)), a.underruns.saturating_sub(self.checks.under), self.checks.worst);
            let key = self.drill_key();
            self.checks.store.book.add(key, range, run);
            if persist {
                self.checks.store.save();
            }
            self.checks.refreshed = None;
            if range.is_some() {
                return Some(history::compare_last(&self.checks.store.book.drills[0].recent));
            }
        }
        None
    }

    pub(super) fn refresh_checks(&mut self, now: Instant) {
        if self.checks.open && !self.manual_play() {
            self.checks.open = false;
            self.checks.mouse = Default::default();
        }
        if !self.checks.open || self.checks.refreshed.is_some_and(|t| now.duration_since(t) < Duration::from_millis(250)) {
            return;
        }
        self.checks.refreshed = Some(now);
        if self.checks.mouse.active() && (!self.raw_mode_active() || self.paused || !self.sens.focused) {
            self.checks.mouse = Default::default();
            self.checks.status = "Mouse test interrupted. Ctrl+Y to restart.".into();
        }
        self.checks.store.poll();
        let a = self.audio.stats();
        let live = self.setup_snapshot(&a);
        let mut rows: Vec<(String, String)> = Vec::new();
        let book = &self.checks.store.book;
        let mut row = |k: &str, v: String| rows.push((k.into(), short(&v, 64)));
        row("CONSISTENCY", "Ctrl+J  close     Ctrl+K  save setup + track".into());
        if let Some(saved) = &book.setup {
            let changes = differences(saved, &live);
            row(
                "SETUP",
                if changes.is_empty() { "Matches saved setup".into() } else { format!("{} changed   /   saved  >  now", changes.len()) },
            );
            row("Tracking", if book.paused { "Off    Ctrl+T  resume" } else { "On    Ctrl+T  pause" }.into());
            for (k, old, new) in changes {
                row(k, format!("{}  >  {}", short(old, 22), short(new, 22)))
            }
        } else {
            row("SETUP", "Loops in memory only. Ctrl+K to keep them.".into())
        }
        row("Mouse", format!("{}   x{}", live["Input"], live["Sensitivity"]));
        row("Display", format!("{}   {}   {}", live["Display"], live.get("Refresh").map_or("-", String::as_str), live["Limiter"]));
        row("Device", live["Device"].clone());
        row("Audio", format!("{}   {}", live["Output"], live["Buffer"]));
        if let Some(reason) = a.fallback_reason {
            row("Fallback", reason)
        }
        row("Stream", format!("{} underruns   {:.2} ms max callback gap", a.underruns, a.max_callback_gap_ms));
        if book.tracking() && self.checks.valid {
            row(
                "This attempt",
                format!("{} underruns   {:.2} ms worst frame gap", a.underruns.saturating_sub(self.checks.under), self.checks.worst),
            );
        }
        row("Offsets", format!("global {}   map {}", live["Global offset"], live["Map offset"]));
        let [hint, x, y] = self.checks.mouse.rows();
        row("MOUSE TEST", hint);
        row("X   mid/max", x);
        row("Y   mid/max", y);
        let range = self.section.range();
        row(
            "PRACTICE",
            format!(
                "{}   {:.2}x   negative = early",
                range.map_or("Full map".into(), |(a, b)| format!("{:.2} - {:.2} s", a / 1000., b / 1000.)),
                self.rate
            ),
        );
        if let Some(d) = book.find(&self.drill_key(), range) {
            row(&format!("Median ({})", d.recent.len()), history::summary(&d.recent));
            if d.recent.len() > 1 {
                row("Latest", history::compare_last(&d.recent));
            }
            if !d.pinned.is_empty() {
                row(&format!("Pinned ({})", d.pinned.len()), history::summary(&d.pinned));
                if let Some(change) = history::changes(&d.recent, &d.pinned) {
                    row("vs pinned", change)
                }
            }
            let id = fingerprint(&live);
            row("Newest first", "Accuracy|Misses|Timing|UR|Max gap".into());
            for run in &d.recent {
                let age = (crate::scores::now_ms().saturating_sub(run.when).max(0) / 60000) as u64;
                let label = if age < 60 {
                    format!("{age}m")
                } else if age < 1440 {
                    format!("{}h", age / 60)
                } else {
                    format!("{}d", age / 1440)
                };
                let flag = if run.underruns > 0 {
                    "drop"
                } else if run.setup != id {
                    "diff"
                } else {
                    ""
                };
                row(
                    &format!("{label} ago {flag}"),
                    format!(
                        "{:.2}%|{:.0}|{}|{}|{:.1} ms",
                        run.accuracy,
                        run.misses,
                        run.bias.map_or("-".into(), |v| format!("{v:+.1} ms")),
                        run.ur.map_or("-".into(), |v| format!("{v:.0}")),
                        run.frame_gap
                    ),
                );
            }
            row("Flags", "drop = underrun    diff = setup changed".into());
        } else {
            row("History", "No matching attempts yet".into())
        }
        row("Ctrl+L   pin", "Ctrl+G  practise last matching loop".into());
        let status = self.checks.store.problem.as_ref().unwrap_or(&self.checks.status);
        if !status.is_empty() {
            row("Status", status.clone())
        }
        self.checks.rows = rows;
    }
}

fn short(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max - 3).collect();
    out.push_str("...");
    out
}

impl Consistency {
    pub(super) fn begin(&mut self, audio: &AudioEngine) {
        self.valid = !self.mouse.active();
        self.worst = 0.;
        self.last_frame = None;
        if !self.store.book.paused {
            self.under = audio.stats().underruns
        }
    }
    pub(super) fn frame(&mut self, now: Instant, playing: bool) {
        if self.store.book.paused {
            return;
        }
        if !playing {
            self.last_frame = None;
            return;
        }
        if let Some(prev) = self.last_frame.replace(now) {
            self.worst = self.worst.max(now.duration_since(prev).as_secs_f64() * 1000.)
        }
    }
    pub(super) fn paint(&self, scene: &mut Scene, w: u32, h: u32) {
        if !self.open || self.rows.is_empty() {
            return;
        }
        let line = (h as f32 * 0.94 / (self.rows.len() as f32 + 1.)).min(w as f32 / 39.).min(28.);
        let x = line * 0.6;
        let width = 37. * line;
        scene.set_window_space(true);
        scene.rect([x, x], [width, line * (self.rows.len() as f32 + 0.8)], [0.035, 0.045, 0.08, 0.96]);
        for (i, (k, v)) in self.rows.iter().enumerate() {
            let y = x + (i as f32 + 0.45) * line;
            let heading = matches!(k.as_str(), "CONSISTENCY" | "SETUP" | "PRACTICE" | "MOUSE TEST");
            let accent = if heading { [0.32, 0.95, 0.81, 1.] } else { [0.70, 0.77, 0.9, 1.] };
            scene.text([x + line * 0.55, y], line * 0.66, accent, Align::Left, k);
            let scale = if v.len() > 50 { 0.56 } else { 0.66 };
            let color = [0.96, 0.97, 1., 1.];
            if k.contains(" ago ") || k == "Newest first" {
                for (offset, field) in [8., 14., 19., 25., 30.].into_iter().zip(v.split('|')) {
                    scene.text([x + line * offset, y], line * 0.66, if k == "Newest first" { accent } else { color }, Align::Left, field);
                }
            } else {
                scene.text([x + line * 8., y], line * scale, color, Align::Left, v);
            }
            if k == "MOUSE TEST" {
                self.mouse.paint(scene, [x + width - line * 1.4, y + line * 1.5], line * 1.1)
            }
        }
        scene.set_window_space(false);
    }
}

#[cfg(test)]
mod tests;
