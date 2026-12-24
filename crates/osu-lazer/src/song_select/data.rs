//! What song select shows: sets of difficulties with metadata, behind a small adapter trait. The screen never opens a library
//! itself; a caller gives it a [`SongSource`] (osu-library, a test list, a synthetic 82k list).
//!
//! lazer: osu.Game/Beatmaps/BeatmapSetInfo.cs, BeatmapInfo.cs, BeatmapMetadata.cs (only the fields song select reads)

use crate::text::preferred_text;
use osu_core::{SongSet, Text};
use std::path::PathBuf;
use std::sync::Arc;

/// lazer: osu.Game/Beatmaps/BeatmapOnlineStatus.cs (the values the filter and the pill use)
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, PartialOrd, Ord, Hash)]
pub enum OnlineStatus {
    #[default]
    LocallyModified = -4,
    None = -3,
    Graveyard = -2,
    Wip = -1,
    Pending = 0,
    Ranked = 1,
    Approved = 2,
    Qualified = 3,
    Loved = 4,
}

impl OnlineStatus {
    /// `Enum.GetValues<BeatmapOnlineStatus>()` (ascending by value)
    pub const ALL: [OnlineStatus; 9] = [
        OnlineStatus::LocallyModified,
        OnlineStatus::None,
        OnlineStatus::Graveyard,
        OnlineStatus::Wip,
        OnlineStatus::Pending,
        OnlineStatus::Ranked,
        OnlineStatus::Approved,
        OnlineStatus::Qualified,
        OnlineStatus::Loved,
    ];

    /// The enum member's name (`Enum.GetNames`)
    pub fn name(self) -> &'static str {
        match self {
            OnlineStatus::LocallyModified => "LocallyModified",
            OnlineStatus::None => "None",
            OnlineStatus::Graveyard => "Graveyard",
            OnlineStatus::Wip => "WIP",
            OnlineStatus::Pending => "Pending",
            OnlineStatus::Ranked => "Ranked",
            OnlineStatus::Approved => "Approved",
            OnlineStatus::Qualified => "Qualified",
            OnlineStatus::Loved => "Loved",
        }
    }
}

/// One of the user's collections (`BeatmapCollection`): its GUID (`ID`), name, and the md5 hash of each difficulty in it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct CollectionInfo {
    pub id: String,
    pub name: String,
    pub md5s: Vec<String>,
}

/// One difficulty (`BeatmapInfo`): the library's own row.
pub use osu_core::SongRow as DifficultyInfo;

/// One set (`BeatmapSetInfo`): the library's own [`SongSet`], read through this as if it were its own fields, and what only song select keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct SetInfo {
    /// Shared with the library. Ratings that arrive later are in [`Carousel`](super::carousel::Carousel), not here.
    pub info: Arc<SongSet>,
    /// A stable id that orders ties like `BeatmapSetInfo.ID` (a Guid in lazer; its compare is only the last tie-break).
    pub id: u64,
    /// Only sets owned by this client can be removed. Read-only libraries never opt in.
    pub can_delete: bool,
    pub status: OnlineStatus,
    /// `None` when neither date is known: every set the library makes.
    pub dates: Option<Box<OnlineDates>>,
}

/// `BeatmapSetInfo.DateRanked` and `DateSubmitted` (ms since 1970).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OnlineDates {
    pub ranked_ms: Option<i64>,
    pub submitted_ms: Option<i64>,
}

impl std::ops::Deref for SetInfo {
    type Target = SongSet;
    fn deref(&self) -> &SongSet {
        &self.info
    }
}

/// A change is this set's alone: the library's is copied first.
impl std::ops::DerefMut for SetInfo {
    fn deref_mut(&mut self) -> &mut SongSet {
        Arc::make_mut(&mut self.info)
    }
}

impl SetInfo {
    /// `beatmap.Metadata.Author.Username`: the difficulty's own mapper, else the set's.
    pub fn author_of<'a>(&'a self, d: &'a DifficultyInfo) -> &'a str {
        let own = &d.rare().author;
        if own.is_empty() { &self.creator } else { own }
    }

    /// lazer: osu.Game/Beatmaps/BeatmapMetadataInfoExtensions.cs `GetDisplayTitleRomanisable`'s fields, `RomanisableString(TitleUnicode, Title)` as `PanelBeatmapSet`/`BeatmapTitleWedge` display it.
    pub fn display_title(&self, prefer_unicode: bool) -> &str {
        preferred_text(&self.title_unicode, &self.title, prefer_unicode)
    }

    /// lazer: `RomanisableString(ArtistUnicode, Artist)` (`BeatmapMetadataInfoExtensions.GetDisplayTitleRomanisable`).
    pub fn display_artist(&self, prefer_unicode: bool) -> &str {
        preferred_text(&self.artist_unicode, &self.artist, prefer_unicode)
    }

    /// Adds a difficulty (lists made here and in tests; the library's sets come with their rows).
    pub fn push(&mut self, row: DifficultyInfo) {
        self.difficulties = self.difficulties.iter().cloned().chain([row]).collect();
    }

    /// `OnlineID`; `-1` when the set has none.
    pub fn online(&self) -> i32 {
        self.online_id.map_or(-1, |o| o as i32)
    }

    /// `DateAdded` (ms since 1970), 0 when unknown.
    pub fn date_added(&self) -> i64 {
        self.date_added_ms.unwrap_or(0)
    }

    pub fn dates(&self) -> OnlineDates {
        self.dates.as_deref().copied().unwrap_or_default()
    }

    pub fn of(id: u64, info: Arc<SongSet>) -> SetInfo {
        SetInfo { info, id, can_delete: false, status: OnlineStatus::None, dates: None }
    }

    pub fn new(id: u64, title: impl Into<Text>, artist: impl Into<Text>, creator: impl Into<Text>) -> SetInfo {
        Self::of(id, Arc::new(SongSet { title: title.into(), artist: artist.into(), creator: creator.into(), ..Default::default() }))
    }
}

/// The adapter a caller implements to feed song select. Read-only.
pub trait SongSource {
    /// Every set, in any order (song select sorts them).
    fn sets(&self) -> Vec<SetInfo>;
    /// The path of the picture behind a difficulty (the panel and the wedge background), `None` when it has none.
    fn background_path(&self, set: &SetInfo, difficulty: &DifficultyInfo) -> Option<PathBuf>;
}

/// A source that is a plain list (tests, the synthetic benchmark).
pub struct VecSource {
    pub sets: Vec<SetInfo>,
}

impl SongSource for VecSource {
    fn sets(&self) -> Vec<SetInfo> {
        self.sets.clone()
    }

    fn background_path(&self, _set: &SetInfo, _difficulty: &DifficultyInfo) -> Option<PathBuf> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lazer: `RomanisableString.GetPreferred` (osu-framework's `LocalisationTest`/`TestSceneRomanisableSpriteText`: either side may be empty).
    #[test]
    fn preferred_text_picks_the_preferred_side_and_falls_back_when_it_is_empty() {
        assert_eq!(preferred_text("orig", "roman", true), "orig");
        assert_eq!(preferred_text("orig", "roman", false), "roman");
        assert_eq!(preferred_text("", "roman", true), "roman", "no original: romanised");
        assert_eq!(preferred_text("", "roman", false), "roman");
        assert_eq!(preferred_text("orig", "", true), "orig", "no romanised: original");
        assert_eq!(preferred_text("orig", "", false), "orig");
        assert_eq!(preferred_text("", "", true), "");
        assert_eq!(preferred_text("", "", false), "");
    }

    #[test]
    fn display_title_and_artist_prefer_unicode_and_fall_back_per_field() {
        let mut s = SetInfo::new(1, "Romanised Title", "Romanised Artist", "mapper");
        s.title_unicode = "元のタイトル".into();
        s.artist_unicode = "元のアーティスト".into();
        assert_eq!(s.display_title(true), "元のタイトル");
        assert_eq!(s.display_title(false), "Romanised Title");
        assert_eq!(s.display_artist(true), "元のアーティスト");
        assert_eq!(s.display_artist(false), "Romanised Artist");

        // missing originals fall back to the ordinary fields, each field on its own
        s.title_unicode = Text::default();
        assert_eq!(s.display_title(true), "Romanised Title");
        assert_eq!(s.display_artist(true), "元のアーティスト", "the artist still prefers its original");
        s.artist_unicode = Text::default();
        assert_eq!(s.display_artist(true), "Romanised Artist");
    }
}
