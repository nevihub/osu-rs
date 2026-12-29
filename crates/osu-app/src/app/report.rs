//! The run summary and the diagnostics record of a play.
use super::*;

impl App {
    pub(crate) fn report(&self) {
        let s = &self.stats;
        let n = s.frames.saturating_sub(1).max(1) as f64;
        crate::say!("--- run summary ---");
        crate::say!("frames drawn: {}", s.frames);
        crate::say!(
            "frame time: average {:.3} ms ({:.0} fps), worst {:.3} ms",
            s.sum_frame.as_secs_f64() * 1000.0 / n,
            n / s.sum_frame.as_secs_f64().max(1e-9),
            s.worst_frame.as_secs_f64() * 1000.0
        );
        crate::say!("clock at exit: {:.1} ms (rate {:.2}x, lead-in start {:.0} ms)", self.clock.now_ms(), self.rate, self.lead_in);
        crate::say!(
            "clock went backwards: {} ({} times outside seeks, worst step {:.3} ms{})",
            if s.backwards > 0 { "yes" } else { "no" },
            s.backwards,
            s.worst_back_ms,
            s.first_back_at.map_or(String::new(), |t| format!(", first at clock {t:.1} ms"))
        );
        if let Some(p) = &self.sound.player {
            let st = &p.stats;
            let kinds: Vec<String> = crate::sounds::CueKind::all().iter().filter(|k| st.shots[k.index()] > 0).map(|k| format!("{} {}", k.name(), st.shots[k.index()])).collect();
            crate::say!(
                "hit sounds: {} one-shots played ({}), {} silent or missing, {} dropped by the engine; loops started {}, refused {}",
                st.total_shots(),
                kinds.join(", "),
                st.silent,
                st.dropped,
                st.loops_started,
                st.loops_refused
            );
        }
        match &self.feed.raw {
            Some(r) => crate::say!(
                "input: raw input thread; {} button events judged {}, stamp to judge: average {:.3} ms, worst {:.3} ms; {} events dropped",
                s.raw_buttons,
                if self.args.lazer_input_timing { "on the gameplay clock" } else { "at their own stamps" },
                s.raw_delay_sum_ms / s.raw_buttons.max(1) as f64,
                s.raw_delay_max_ms,
                r.dropped().saturating_sub(self.feed.raw_dropped_base)
            ),
            None => crate::say!("input: stamped by winit when the window handled it (no raw input)"),
        }
        if s.present_frames > 0 {
            crate::say!(
                "input to screen: {} frames with a button, raw stamp to the return of the present call: average {:.3} ms, worst {:.3} ms (scan-out comes after this; it is not measured here)",
                s.present_frames,
                s.present_delay_sum_ms / s.present_frames as f64,
                s.present_delay_max_ms
            );
        }
        print_audio_output(&self.audio, "audio output");
        let a = self.audio.stats();
        crate::latency_view::print_summary(&a, &self.audio.hit_latency(), s.audio_reopens);
        crate::say!(
            "practice: {} loop jumps, {} section attempts, {} pitch mode switches, failed {}",
            s.loop_jumps,
            self.section.attempts,
            s.pitch_switches,
            self.fail_at.map_or("no".to_string(), |t| format!("at {:.1} s", t / 1000.0))
        );
        crate::say!(
            "exit reason: {}",
            match self.end {
                PlayEnd::ExitAfter => "--exit-after",
                PlayEnd::Finished => "map finished, back to the menu",
                PlayEnd::Esc if self.from_menu => "Esc, back to the menu",
                PlayEnd::Esc => "Esc",
                PlayEnd::Retry => "retry, through the player loader",
                PlayEnd::QuickRetry => "quick retry, through the player loader",
                PlayEnd::Results => "map finished, results screen",
                PlayEnd::Closed => "window closed",
            }
        );
    }
    /// This play so far as a diagnostics record (see [`crate::diag`]): the map, the settings it ran with, the frame
    /// and input numbers, the audio device's counters and how it ended. Built at pause, results and the end.
    pub(super) fn diag_record(&self, outcome: &str) -> serde_json::Value {
        use serde_json::json;
        let a = self.audio.stats();
        let (waits, wait_ms) = crate::diag::gate_waits();
        let mut m = self.stats.d.to_json();
        m.insert("outcome".into(), json!(outcome));
        m.insert("map".into(), json!({ "title": self.map_info.title, "difficulty": self.map_info.diff_name, "set_id": self.map_info.set_id, "md5": self.map_info.md5 }));
        m.insert("mods".into(), json!(self.args.extras.play_codes(&self.mods).join("+")));
        m.insert("rate".into(), json!(self.rate));
        m.insert("start_rate".into(), json!(self.score.start_rate));
        m.insert("scorable".into(), json!(self.score.scorable));
        m.insert("watch_mode".into(), json!(self.watch.replay.is_some()));
        m.insert("scenario".into(), json!({
            "auto": self.args.auto, "mute": self.args.mute, "start_at_ms": self.args.start_at,
            "exit_after_s": self.args.exit_after, "loop_ms": self.args.loop_points, "loop_lead_in_ms": self.args.loop_lead_in,
        }));
        m.insert("skin".into(), json!({ "name": self.stats.d.skin_name, "load_ms": self.stats.d.skin_load_ms }));
        m.insert("load".into(), crate::diag::load_stages());
        m.insert("raw_input".into(), json!(self.feed.raw.is_some()));
        if let Some(trace) = &self.stats.trace {
            m.insert("input_trace".into(), trace.export(&self.audio, self.feed.qpc));
            m.insert("lazer_input_timing".into(), json!(self.args.lazer_input_timing));
            m.insert("raw_dropped".into(), json!(self.feed.raw.as_ref().map(|r| r.dropped().saturating_sub(self.feed.raw_dropped_base))));
        }
        m.insert("music_gate_waits".into(), json!({ "count": waits.saturating_sub(self.stats.d.gate_base.0), "total_ms": ((wait_ms - self.stats.d.gate_base.1) * 1000.0).round() / 1000.0 }));
        m.insert("audio".into(), crate::latency_view::audio_json(&a, self.stats.audio_reopens, self.sound.player.as_ref().map(|p| p.stats.dropped)));
        m.insert("audio_latency".into(), crate::latency_view::to_json(&self.audio.hit_latency(), &self.audio.hit_latency_buckets(), &a));
        if let Some(r) = &self.results.summary {
            m.insert("result".into(), json!({ "accuracy": r.accuracy, "score": r.total_score, "max_combo": r.max_combo, "miss": r.miss }));
        }
        serde_json::Value::Object(m)
    }

    /// The play is over: its record joins the run and the run file is written (the window is back on the menu or
    /// closing, so no frame is waiting for the disk).
    pub(crate) fn record_diag(&mut self) {
        let outcome = if self.fail_at.is_some() {
            "failed"
        } else if self.results.shown {
            "completed"
        } else {
            "quit"
        };
        let rec = self.diag_record(outcome);
        crate::diag::end_play(rec);
        crate::diag::flush();
    }

    /// An export is allowed now: the play is paused, failed, showing its results or over, never mid-frame gameplay
    /// (writing the file would be a hitch).
    pub(crate) fn can_export(&self) -> bool {
        self.pause.flow.paused() || self.screen != PlayPhase::Play || self.over
    }
}
