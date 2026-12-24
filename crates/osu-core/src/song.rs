//! One listed difficulty as the library reads it and song select shows it: both hold the same rows.
use crate::Text;

/// The MD5 text of a `.osu` file. 32 lowercase hex digits are kept as their 16 bytes and anything else as it is written, so every
/// text reads back exactly and two are equal when their texts are.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Md5(Kept);

#[derive(Clone, PartialEq, Eq, Hash)]
enum Kept {
    Hex([u8; 16]),
    Other(Text),
}

/// 32 hex digits of either case as bytes.
fn parse(s: &str) -> Option<[u8; 16]> {
    let (pairs, []) = s.as_bytes().as_chunks::<2>() else { return None };
    let mut out = [0; 16];
    if pairs.len() != out.len() {
        return None;
    }
    for (o, [h, l]) in out.iter_mut().zip(pairs) {
        *o = ((*h as char).to_digit(16)? * 16 + (*l as char).to_digit(16)?) as u8;
    }
    Some(out)
}

impl Md5 {
    /// The hash as bytes, for lookups that take hex digits of either case; `None` when the text is no MD5.
    pub fn key(&self) -> Option<[u8; 16]> {
        match &self.0 {
            Kept::Hex(b) => Some(*b),
            Kept::Other(t) => parse(t),
        }
    }

    /// Calls `f` with the text, allocating nothing.
    pub fn with_str<R>(&self, f: impl FnOnce(&str) -> R) -> R {
        match &self.0 {
            Kept::Hex(bytes) => {
                let mut text = [0; 32];
                for (pair, b) in text.as_chunks_mut::<2>().0.iter_mut().zip(bytes) {
                    *pair = [b >> 4, b & 15].map(|n| b"0123456789abcdef"[usize::from(n)]);
                }
                f(std::str::from_utf8(&text).expect("hex digits"))
            }
            Kept::Other(t) => f(t),
        }
    }

    pub fn is_empty(&self) -> bool {
        matches!(&self.0, Kept::Other(t) if t.is_empty())
    }
}

impl<S: AsRef<str>> From<S> for Md5 {
    fn from(s: S) -> Self {
        let s = s.as_ref();
        let lower = !s.bytes().any(|b| b.is_ascii_uppercase());
        Self(parse(s).filter(|_| lower).map_or_else(|| Kept::Other(s.into()), Kept::Hex))
    }
}

impl PartialEq<str> for Md5 {
    fn eq(&self, other: &str) -> bool {
        self.with_str(|s| s == other)
    }
}

impl std::fmt::Display for Md5 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.with_str(|s| f.write_str(s))
    }
}

impl std::fmt::Debug for Md5 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.with_str(|s| std::fmt::Debug::fmt(s, f))
    }
}

/// lazer: osu.Game/Beatmaps/BeatmapInfo.cs (the fields the library lists and song select reads). A set's rows are one shared allocation (`Arc<[SongRow]>`), so a big library is in memory once.
#[derive(Debug, Clone, PartialEq)]
pub struct SongRow {
    pub name: Text,
    pub audio_file: Text,
    /// lazer: `BeatmapMetadata.BackgroundFile`; empty when the map has no background.
    pub background_file: Text,
    /// Song length as stored by lazer; `0.0` when unknown (old lazer imports, all imported sets).
    pub length_ms: f64,
    /// Lazer: stored value. Imported: from the first uncommented timing point; `0.0` when unknown.
    pub bpm: f64,
    /// Lazer's stored star rating, or the one rated here when the library was opened; `None` when there is none. Song select starts
    /// from it and keeps later ratings beside the rows.
    pub star_rating: Option<f64>,
    /// lazer: `BeatmapInfo.MD5Hash`.
    pub md5: Option<Md5>,
    /// Lazer's `BeatmapInfo.LastPlayed` as milliseconds since 1970; `None` when never played or unknown.
    pub last_played_ms: Option<i64>,
    /// The map's preview point (`PreviewTime`) in ms, when known without reading the `.osu` file: lazer's stored value
    /// when the index has one (`preview_time_ms`), the file's own value (format offset applied) for imported sets.
    /// `None` when unknown or when the map has no preview point.
    pub preview_time_ms: Option<i64>,
    /// lazer: `BeatmapInfo.Difficulty` (`BeatmapDifficulty`): the stored `ApproachRate`, `CircleSize`, `OverallDifficulty` and
    /// `DrainRate` (HP) of the difficulty, before mods. Lazer: its database; imported and stable sets: the `.osu` file's
    /// `[Difficulty]` section as `LegacyBeatmapDecoder` reads it (clamped to 0..10, AR = OD when the file has no ApproachRate,
    /// 5 for a missing key). An index file written before these existed has `5.0` for all four.
    pub approach_rate: f32,
    pub circle_size: f32,
    pub overall_difficulty: f32,
    pub drain_rate: f32,
    /// `None` for [`Rare::default`]: every row the library makes.
    pub rare: Option<Box<Rare>>,
}

/// lazer: osu.Game/Beatmaps/BeatmapInfo.cs (what song select reads that the library does not know yet, so it is hardly ever set).
#[derive(Debug, Clone, PartialEq)]
pub struct Rare {
    /// `BeatmapMetadata.Author.Username` of this difficulty (a guest difficulty has its own mapper); empty = the set's creator.
    // shortcut: the library carries only the set's creator, so a guest difficulty reads "mapped by <set creator>". The panel, the title wedge and the `creator=` filter read this field; the free search terms, the author sort and the author group still read the set's creator. Upgrade when the library reads each difficulty's author (and its tags, source and title, which lazer also keeps per beatmap).
    pub author: String,
    /// `Ruleset.OnlineID` (0 = osu!standard). Song select shows osu!standard only (`FilterCriteria.Ruleset`).
    pub ruleset: i32,
    /// `OnlineID`; `-1` when the difficulty has none
    pub online_id: i32,
    /// `Hidden`
    pub hidden: bool,
    /// `BeatDivisor`
    pub beat_divisor: i32,
}

static PLAIN: Rare = Rare { author: String::new(), ruleset: 0, online_id: -1, hidden: false, beat_divisor: 4 };

impl Default for Rare {
    fn default() -> Self {
        PLAIN.clone()
    }
}

impl SongRow {
    pub fn rare(&self) -> &Rare {
        self.rare.as_deref().unwrap_or(&PLAIN)
    }
}

/// lazer: BeatmapInfo's and `BeatmapDifficulty`'s initial values.
impl Default for SongRow {
    fn default() -> Self {
        SongRow {
            name: Text::default(),
            audio_file: Text::default(),
            background_file: Text::default(),
            length_ms: 0.0,
            bpm: 0.0,
            star_rating: None,
            md5: None,
            last_played_ms: None,
            preview_time_ms: None,
            approach_rate: 5.0,
            circle_size: 5.0,
            overall_difficulty: 5.0,
            drain_rate: 5.0,
            rare: None,
        }
    }
}

/// lazer: osu.Game/Beatmaps/BeatmapSetInfo.cs with its `BeatmapMetadata` (the set's; what the library lists and song select reads). The library and song select hold one `Arc` of it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SongSet {
    pub title: Text,
    /// lazer: `BeatmapMetadata.TitleUnicode` (the original-language title) of the first osu!standard difficulty.
    /// Empty when the source has none or it is the same text as `title`: display falls back to `title` then
    /// (lazer `BeatmapMetadataInfoExtensions.GetDisplayTitleRomanisable`; STRONG, read in the source).
    pub title_unicode: Text,
    pub artist: Text,
    /// lazer: `BeatmapMetadata.ArtistUnicode`; empty exactly as `title_unicode` is for `title`.
    pub artist_unicode: Text,
    pub creator: Text,
    pub online_id: Option<u64>,
    /// Lazer's `BeatmapSetInfo.DateAdded` as milliseconds since 1970; `None` for imported sets and older indexes.
    pub date_added_ms: Option<i64>,
    /// lazer: `BeatmapMetadata.Tags` of the first osu!standard difficulty (space separated); empty when unknown (an older index).
    pub tags: Text,
    /// lazer: `BeatmapMetadata.Source` (the song's origin: a game, a series); empty when unknown.
    pub song_source: Text,
    /// lazer: `BeatmapMetadata.UserTags` (assigned online; empty for a library that never saw them).
    pub user_tags: Vec<String>,
    /// Ratings that arrive later are kept by song select, not here.
    pub difficulties: std::sync::Arc<[SongRow]>,
}

#[cfg(test)]
#[path = "../tests/it/song_tests.rs"]
mod tests;
