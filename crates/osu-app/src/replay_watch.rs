//! Replay folder watcher, app side (osu-rs only, a practice tool): the polling thread and the
//! launch a found replay opens. The headless watcher itself — the folder poll, the MD5
//! lookups — is osu-practice's `replay_watch`, re-exported here.
//!
//! The player points the game at one folder (for example stable's `Replays`
//! folder or the folder lazer exports to). While the game sits in the main
//! menu or song select, a new `.osr` file that appears there is offered as a
//! notification ("click to watch"); clicking it opens the replay on the
//! matching map. A replay whose map is not in the library is reported as
//! such and opens nothing. Off by default (no folder set, no thread).
//!
//! The folder is only ever read, never written. Polling is `std::fs` on a
//! worker thread about once a second (the same shape as the dropped-file
//! importer and the updater: the work runs off the frame path and the window
//! thread takes the finished events once), and never while a play runs.

use osu_library::Library;
use std::path::Path;

pub use osu_practice::watch_thread::Handle;
pub use osu_practice::replay_watch::{difficulty_for_md5, title_for_md5, Event, Found, Watcher, POLL_INTERVAL_MS};

/// What starts the replay file at `path` on its map in `lib`: the file's own
/// mods and speed, the file as the input (the road a saved score's replay
/// takes in `menu_screen::replay_launch`). A replay whose map is not in the
/// library is refused here, so nothing opens for it.
pub fn launch_for(lib: &Library, path: &Path) -> Result<crate::screen_flow::Launch, String> {
    let osr = crate::replays::read(path)?;
    let difficulty = difficulty_for_md5(lib, &osr.beatmap_md5).ok_or_else(|| format!("{}: its map is not in your library", path.display()))?;
    let setup = crate::replays::setup_of(&osr)?;
    Ok(crate::screen_flow::Launch {
        difficulty,
        rate: setup.mods.rate,
        mods: setup.mods,
        extras: setup.extras,
        auto: false,
        replay: Some(path.to_path_buf()),
        practice: None,
        quick_restart: false,
    })
}
