//! lazer's results screen for a local solo play, ported onto `osu-ui`.
//!
//! lazer: osu.Game/Screens/Ranking/ (ResultsScreen, SoloResultsScreen, ScorePanel, ScorePanelList, Expanded/*, Contracted/*,
//! Statistics/*). Online parts (leaderboard fetch, avatar, flag, replay download, favourite) are not ported; see each file.

pub mod accuracy;
pub mod heatmap;
pub mod hotkey_retry;
pub mod buttons;
mod collections;
pub mod counter;
pub mod data;
pub mod events;
pub mod expanded;
pub mod panel;
pub mod perf_chart;
pub mod panel_list;
pub mod scroll;
pub mod screen;
pub mod slice;
pub mod stat_items;
pub mod stats_panel;
pub mod statistics;
pub mod textures;
pub mod util;
pub mod widgets;

use crate::hover::LastHoverPlayback;
use crate::report::Reporter;
use events::Outbox;
use osu_ui::InputManager;
use textures::ResultsTextures;

/// Settings the screen reads.
#[derive(Clone, Copy, Debug, Default)]
pub struct Config {
    /// unicode titles and artists
    pub prefer_unicode: bool,
    /// the user's date format for "Played on"
    pub prefer_24_hour: bool,
}

/// Everything a component needs from the host while it builds or updates.
pub struct Env<'a> {
    pub input: &'a mut InputManager,
    pub out: &'a Outbox,
    pub rep: &'a mut dyn Reporter,
    pub circulars: &'a accuracy::Fixups,
    pub textures: &'a ResultsTextures,
    pub hover: LastHoverPlayback,
    pub config: &'a Config,
}
