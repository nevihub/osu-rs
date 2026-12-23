//! What song select shows: sets of difficulties with metadata, behind a small adapter trait. The screen never opens a library
//! itself; a caller gives it a [`SongSource`] (osu-library, a test list, a synthetic 82k list).
//!
//! lazer: osu.Game/Beatmaps/BeatmapSetInfo.cs, BeatmapInfo.cs, BeatmapMetadata.cs (only the fields song select reads)

use crate::text::preferred_text;
use osu_core::Text;
use std::path::PathBuf;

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

/// One difficulty (`BeatmapInfo`).
#[derive(Clone, Debug, PartialEq)]
pub struct DifficultyInfo {
    /// `DifficultyName`
    pub name: Text,
    /// `BeatmapMetadata.Author.Username` of this difficulty (a guest difficulty has its own mapper); empty = the set's `creator`.
    // shortcut: the library (`osu-library`) carries only the set's creator, so the app leaves this empty and a guest difficulty reads "mapped by <set creator>". The panel, the title wedge and the `creator=` filter read this field; the free search terms, the author sort and the author group still read the set's creator. Upgrade when the library reads each difficulty's author (and its tags, source and title, which lazer also keeps per beatmap).
    pub author: Text,
    /// `Ruleset.OnlineID` (0 = osu!standard). Song select shows osu!standard only (`FilterCriteria.Ruleset`).
    pub ruleset: i32,
    /// `StarRating`. shortcut: the caller supplies it (osu-library has lazer's stored value or nothing; 0 is shown as "0.00").
    pub star_rating: f64,
    /// `Length` in ms
    pub length_ms: f64,
    pub bpm: f64,
    pub approach_rate: f32,
    pub drain_rate: f32,
    pub circle_size: f32,
    pub overall_difficulty: f32,
    /// `OnlineID`; `-1` when the difficulty has none
    pub online_id: i32,
    /// `Hidden`
    pub hidden: bool,
    /// `LastPlayed` (ms since 1970)
    pub last_played_ms: Option<i64>,
    /// `MD5Hash`
    pub md5: Text,
    /// The background picture's file name inside the set (`BeatmapMetadata.BackgroundFile`); empty when none.
    pub background_file: Text,
    /// `BeatDivisor`
    pub beat_divisor: i32,
}

impl DifficultyInfo {
    /// `beatmap.Metadata.Author.Username`: the difficulty's own mapper, else the set's.
    pub fn author_of<'a>(&'a self, set: &'a SetInfo) -> &'a str {
        if self.author.is_empty() { &set.creator } else { &self.author }
    }
}

impl Default for DifficultyInfo {
    fn default() -> Self {
        DifficultyInfo {
            name: Text::default(),
            author: Text::default(),
            ruleset: 0,
            star_rating: 0.0,
            length_ms: 0.0,
            bpm: 0.0,
            approach_rate: 5.0,
            drain_rate: 5.0,
            circle_size: 5.0,
            overall_difficulty: 5.0,
            online_id: -1,
            hidden: false,
            last_played_ms: None,
            md5: Text::default(),
            background_file: Text::default(),
            beat_divisor: 4,
        }
    }
}

/// One set (`BeatmapSetInfo` with its `BeatmapMetadata`; the metadata is the set's, as in the library).
#[derive(Clone, Debug, PartialEq)]
pub struct SetInfo {
    /// A stable id that orders ties like `BeatmapSetInfo.ID` (a Guid in lazer; its compare is only the last tie-break).
    pub id: u64,
    /// Only sets owned by this client can be removed. Read-only libraries never opt in.
    pub can_delete: bool,
    pub online_id: i32,
    pub title: Text,
    pub title_unicode: Text,
    pub artist: Text,
    pub artist_unicode: Text,
    pub creator: Text,
    pub source: Text,
    pub tags: Text,
    /// `BeatmapMetadata.UserTags` (online-assigned; empty offline)
    pub user_tags: Vec<String>,
    /// `DateAdded` (ms since 1970)
    pub date_added_ms: i64,
    pub date_ranked_ms: Option<i64>,
    pub date_submitted_ms: Option<i64>,
    pub status: OnlineStatus,
    pub difficulties: Vec<DifficultyInfo>,
}

impl SetInfo {
    /// lazer: osu.Game/Beatmaps/BeatmapMetadataInfoExtensions.cs `GetDisplayTitleRomanisable`'s fields, `RomanisableString(TitleUnicode, Title)` as `PanelBeatmapSet`/`BeatmapTitleWedge` display it.
    pub fn display_title(&self, prefer_unicode: bool) -> &str {
        preferred_text(&self.title_unicode, &self.title, prefer_unicode)
    }

    /// lazer: `RomanisableString(ArtistUnicode, Artist)` (`BeatmapMetadataInfoExtensions.GetDisplayTitleRomanisable`).
    pub fn display_artist(&self, prefer_unicode: bool) -> &str {
        preferred_text(&self.artist_unicode, &self.artist, prefer_unicode)
    }

    pub fn new(id: u64, title: impl Into<Text>, artist: impl Into<Text>, creator: impl Into<Text>) -> SetInfo {
        SetInfo {
            id,
            can_delete: false,
            online_id: -1,
            title: title.into(),
            title_unicode: Text::default(),
            artist: artist.into(),
            artist_unicode: Text::default(),
            creator: creator.into(),
            source: Text::default(),
            tags: Text::default(),
            user_tags: Vec::new(),
            date_added_ms: 0,
            date_ranked_ms: None,
            date_submitted_ms: None,
            status: OnlineStatus::None,
            difficulties: Vec::new(),
        }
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
