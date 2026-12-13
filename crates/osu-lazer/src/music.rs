//! The shuffled playlist used by the offline menus.
//! lazer: MusicController.cs MusicController.prev, next, getNextRandom.

use crate::rng::DotNetRandom;
use std::collections::{HashSet, VecDeque};

#[derive(Clone, Copy, Debug)]
pub enum Request {
    Next,
    Previous { track_ms: f64 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrackChange {
    None,
    Restart,
    Play(usize),
}

/// Set indices refer to the current library in import order. The controller
/// never sees UI sorting, search filters or asset availability.
pub struct Playlist {
    rng: DotNetRandom,
    history: VecDeque<usize>,
    position: usize,
    played: HashSet<usize>,
}

impl Playlist {
    pub fn new(seed: i32) -> Self {
        Self { rng: DotNetRandom::new(seed), history: VecDeque::new(), position: 0, played: HashSet::new() }
    }

    /// An index can name a different set after an import, restore or removal.
    pub fn reset(&mut self) {
        self.history.clear();
        self.played.clear();
        self.position = 0;
    }

    fn choose(&mut self, mut sets: impl Iterator<Item = usize> + Clone) -> Option<usize> {
        let n = sets.clone().count();
        if n == 0 { None } else { sets.nth(self.rng.next_int(n as i32) as usize) }
    }

    /// IntroScreen.load picks an initial map outside the navigation history.
    /// With menu music off, its RNG.Next(0, setCount - 1) has an exclusive
    /// upper bound. The themed intro's background can use any set.
    pub fn initial(&mut self, mut sets: impl Iterator<Item = usize> + Clone, themed: bool) -> Option<usize> {
        if themed { return self.choose(sets) }
        let bound = sets.clone().count().checked_sub(1)?;
        sets.nth(self.rng.next_int(bound as i32) as usize)
    }

    pub fn navigate(&mut self, sets: impl Iterator<Item = usize> + Clone, current: Option<usize>,
                    request: Request, true_random: bool, allow_control: bool) -> TrackChange {
        if !allow_control {
            return TrackChange::None;
        }
        if let Request::Previous { track_ms } = request
            && track_ms >= 5000.0
        {
            return TrackChange::Restart;
        }
        let mut peek = sets.clone();
        let Some(first) = peek.next() else { return TrackChange::None };
        if peek.next().is_none() {
            return TrackChange::Play(first);
        }
        // Check the existing history before consulting RandomSelectAlgorithm.
        let back = matches!(request, Request::Previous { .. });
        if back && self.position > 0 {
            self.position -= 1;
            return TrackChange::Play(self.history[self.position]);
        }
        if !back && self.position + 1 < self.history.len() {
            self.position += 1;
            return TrackChange::Play(self.history[self.position]);
        }

        let others = sets.filter(|&s| Some(s) != current);
        if true_random {
            return self.choose(others).map_or(TrackChange::None, TrackChange::Play);
        }

        let mut unseen = others.clone().filter(|s| !self.played.contains(s));
        let count = unseen.clone().count();
        let selected = if count != 0 {
            unseen.nth(self.rng.next_int(count as i32) as usize)
        } else {
            self.reset();
            self.choose(others)
        };
        let Some(set) = selected else { return TrackChange::None };
        self.played.insert(set);
        if back {
            self.history.push_front(set);
            self.position = 0;
        } else {
            self.history.push_back(set);
            self.position = self.history.len() - 1;
        }
        TrackChange::Play(set)
    }
}
