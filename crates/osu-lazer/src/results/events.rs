//! What the results screen tells the app.

use super::data::ScoreRank;
use crate::report::{Reporter, SamplePlay};
use osu_ui::Easing;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// What the app does in answer to the results screen.
#[derive(Clone, Debug, PartialEq)]
pub enum ResultsEvent {
    /// `RetryButton` / `Ctrl+R`-style retry: `player.Restart()` (lazer: `ResultsScreen.OnRetry`): start the same map again.
    Retry,
    /// `Screen.Exit()` (the Back button, `GlobalAction.Back` with the statistics hidden, `QuickExit`): go back to song select.
    Back,
    /// `GlobalAction.Select` / the expand button toggled the statistics panel (the app dims the background, `onStatisticsStateChanged`).
    StatisticsToggled { shown: bool },
    /// `ReplayDownloadButton`'s action of a locally available replay (`game.PresentScore(score, ScorePresentType.Gameplay)`): watch the
    /// selected score's replay.
    WatchReplay,
    /// A membership toggle or a create, rename or delete from Manage Collections.
    CollectionsChanged(crate::song_select::collections::CollectionChange),
    /// The selected score changed (`ScorePanelList.SelectedScore`).
    ScoreSelected { id: u64 },
    /// A sample of lazer's resources to play.
    Sound(SamplePlay),
    /// `Results/applause-*`: lazer plays the applause of the rank (`AccuracyCircle.applauseSample`); the file is chosen by the rank.
    Applause(ScoreRank),
    /// `ApplyToBackground`: the screen's background blur (`Background.BlurAmount`, `BlurTo`) and dim colour.
    Background { blur: f32, dim_gray: f32, duration: f64, easing: Easing },
}

/// The events a handler or an update produced, until the host takes them.
#[derive(Clone, Default)]
pub struct Outbox {
    events: Rc<RefCell<Vec<ResultsEvent>>>,
    volume: Rc<Cell<Option<f64>>>,
    /// the rank of an applause the screen has not turned into its sample node yet
    applause: Rc<Cell<Option<ScoreRank>>>,
}

impl Outbox {
    pub fn push(&self, e: ResultsEvent) {
        self.events.borrow_mut().push(e);
    }

    pub fn take(&self) -> Vec<ResultsEvent> {
        std::mem::take(&mut *self.events.borrow_mut())
    }

    /// `audio.Samples` volume adjustment (1 is none)
    pub fn set_global_volume(&self, v: f64) {
        self.volume.set(Some(v));
    }

    /// `sample.Play()` of `name` at `frequency`.
    pub fn play(&self, rep: &mut dyn Reporter, name: &str, frequency: f64) {
        let mut p = SamplePlay::new(name);
        p.frequency = frequency;
        self.play_sample(rep, p);
    }

    pub fn play_sample(&self, rep: &mut dyn Reporter, mut p: SamplePlay) {
        p.global_volume = self.volume.get().unwrap_or(1.0);
        p.report(rep);
        self.push(ResultsEvent::Sound(p));
    }

    pub fn applause(&self, rank: ScoreRank) {
        self.applause.set(Some(rank));
        self.push(ResultsEvent::Applause(rank));
    }

    /// The rank of an applause asked since the last call (`ResultsScreen.PlayApplause` runs on the screen).
    pub fn take_applause(&self) -> Option<ScoreRank> {
        self.applause.take()
    }
}
