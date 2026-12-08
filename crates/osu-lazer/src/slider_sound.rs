use std::cell::Cell;

// lazer: osu.Game/Graphics/UserInterface/OsuSliderBar.cs OsuSliderBar.playSample
#[derive(Default)]
pub(crate) struct SliderSound {
    last_sample_time: Cell<f64>,
    last_sample_value: Cell<f64>,
}

impl SliderSound {
    pub(crate) fn adjust(&self, time: f64, value: f64, normalized: f32) -> Option<crate::report::SamplePlay> {
        if time - self.last_sample_time.get() <= 30.0 || value == self.last_sample_value.get() {
            return None;
        }
        self.last_sample_time.set(time);
        self.last_sample_value.set(value);
        let mut sample = crate::report::SamplePlay::new("UI/notch-tick");
        sample.frequency = 0.99f32 as f64 + crate::rng::next_double_max(0.02f32 as f64) + (normalized * 0.2) as f64;
        if normalized == 0.0 || normalized == 1.0 {
            sample.frequency -= 0.5;
        }
        Some(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slider_defaults_match_lazer_numeric_fields() {
        let sound = SliderSound::default();
        assert!(sound.adjust(30.0, 5.0, 0.5).is_none());
        assert!(sound.adjust(100.0, 0.0, 0.0).is_none());
        assert!(sound.adjust(101.0, 5.0, 0.5).is_some());
    }

    #[test]
    fn slider_checks_the_last_sounded_value_and_strict_30_ms_boundary() {
        let sound = SliderSound::default();
        assert!(sound.adjust(100.0, 5.0, 0.5).is_some());
        assert!(sound.adjust(130.0, 6.0, 0.6).is_none());
        assert!(sound.adjust(140.0, 5.0, 0.5).is_none());
        assert!(sound.adjust(140.0, 6.0, 0.6).is_some());
    }
}
