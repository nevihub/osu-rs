//! The beatmap mirror client behind the beatmap listing: a JSON search and a direct `.osz` download. No osu! login, no osu! API.
//!
//! # The mirror
//!
//! Default: **catboy.best** (the "Mino" mirror, <https://catboy.best>), checked on 2026-12-06 with real requests.
//! - Search: `GET {base}/api/v2/search?query=<text>&limit=<n>&offset=<n>&status=<n>&mode=0` answers a JSON array of beatmap sets in the
//!   shape of osu!web's `beatmapset` object (title, artist, creator, covers, `beatmaps`, play and favourite counts, ...).
//!   `status` is osu!web's number (-2 graveyard, 0 pending, 1 ranked, 3 qualified, 4 loved; left out: any). The mirror has **no** server side
//!   sort, genre or language filter (`sort=`, `genre=`, `language=` are ignored), so the listing offers none of them.
//! - Download: `GET {base}/d/<set id>n` is the `.osz` without its video (`/d/<id>` keeps the video). No key, no cookie.
//! - Covers: the search answer names `assets.ppy.sh` picture URLs; they are fetched from there (a static picture host, no login).
//!   The mirror's own `/preview/background` route is gone (404, sunset 2026-06-01).
//! - Limits: the mirror answers `X-Ratelimit-Limit: 1200` (per minute, per address). A request needs a `User-Agent` that names the
//!   application (a bare client gets a 403). The mirror publishes no terms of use; it is a free community service, so osu-rs asks for a
//!   page at a time, 3 cover pictures at a time and 1 download at a time, and sends only `osu-rs/<version>` as its identity.
//!
//! The base URL is a setting, so another mirror with the same routes (or this one under a new name) can be used when this one goes down.
//!
//! # Privacy and the off switch
//!
//! The only thing a request carries is the search words, the paging numbers and the User-Agent `osu-rs/<version>`. Nothing from the
//! player's lazer data, no paths, no names. [`Mirror`] holds the "downloads on" switch: while it is off **no request is made at all**
//! (every call answers [`MirrorError::Disabled`] before the [`Http`] transport is touched).
//!
//! The transport is the [`Http`] trait, so the tests run on fixed answers and never touch the network.

use serde::Deserialize;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// The mirror used until the player names another one.
pub const DEFAULT_BASE_URL: &str = "https://catboy.best";

/// Cards asked for per page. lazer's listing asks for 50; 30 keeps the pictures to fetch per page small.
pub const PAGE_SIZE: usize = 30;

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum MirrorError {
    /// The "downloads on" setting is off: nothing was sent.
    #[error("online downloads are turned off")]
    Disabled,
    #[error("network error: {0}")]
    Network(String),
    #[error("the mirror answered HTTP {0}")]
    Status(u16),
    #[error("cannot read the mirror's answer: {0}")]
    Parse(String),
    /// The body ended before `Content-Length` said it would.
    #[error("the download was cut off after {got} of {expected} bytes")]
    Truncated { got: u64, expected: u64 },
    #[error("the download is not a beatmap archive")]
    NotAnArchive,
    /// The body ran past the largest download accepted (or past its own `Content-Length`).
    #[error("the download is larger than the {limit} bytes allowed")]
    TooLarge { limit: u64 },
    #[error("cancelled")]
    Cancelled,
    #[error("file error: {0}")]
    Io(String),
    #[error("not an allowed address: {0}")]
    BadUrl(String),
}

// ---- transport ----

/// One answer: the status, the announced length and the body to read.
pub struct HttpResponse {
    pub status: u16,
    pub content_length: Option<u64>,
    pub body: Box<dyn Read + Send>,
}

/// The one thing the client needs from a network: a `GET`. Tests give it fixed answers.
pub trait Http: Send + Sync {
    fn get(&self, url: &str) -> Result<HttpResponse, MirrorError>;
}

/// The real transport: `ureq` over rustls (ring provider, bundled web roots).
pub struct UreqHttp {
    agent: ureq::Agent,
}

impl Default for UreqHttp {
    fn default() -> Self {
        Self::new()
    }
}

impl UreqHttp {
    pub fn new() -> UreqHttp {
        use std::time::Duration;
        // the one TLS setup and User-Agent (`osu-rs/<version>`) every web call of osu-rs shares
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .tls_config(osu_update::ring_tls())
            .user_agent(osu_update::user_agent())
            .http_status_as_error(false)
            .max_redirects(3)
            .timeout_connect(Some(Duration::from_secs(10)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_per_read(Some(Duration::from_secs(30)))
            .build()
            .into();
        UreqHttp { agent }
    }
}

impl Http for UreqHttp {
    fn get(&self, url: &str) -> Result<HttpResponse, MirrorError> {
        let resp = self.agent.get(url).call().map_err(|e| MirrorError::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let content_length = resp.body().content_length();
        Ok(HttpResponse { status, content_length, body: Box::new(resp.into_body().into_reader()) })
    }
}

// ---- search ----

/// lazer's `SearchCategory` as far as the mirror can serve it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum StatusFilter {
    /// lazer: `SearchCategory.Any`
    #[default]
    Any,
    Ranked,
    Qualified,
    Loved,
    Pending,
    Graveyard,
}

impl StatusFilter {
    pub const ALL: [StatusFilter; 6] = [StatusFilter::Any, StatusFilter::Ranked, StatusFilter::Qualified, StatusFilter::Loved, StatusFilter::Pending, StatusFilter::Graveyard];

    /// lazer: `SearchCategory` descriptions (`BeatmapsStrings.ListingSearchFiltersStatus*`).
    pub fn label(self) -> &'static str {
        match self {
            StatusFilter::Any => "Any",
            StatusFilter::Ranked => "Ranked",
            StatusFilter::Qualified => "Qualified",
            StatusFilter::Loved => "Loved",
            StatusFilter::Pending => "Pending",
            StatusFilter::Graveyard => "Graveyard",
        }
    }

    /// osu!web's status number (`None`: no `status` parameter).
    pub fn number(self) -> Option<i32> {
        match self {
            StatusFilter::Any => None,
            StatusFilter::Ranked => Some(1),
            StatusFilter::Qualified => Some(3),
            StatusFilter::Loved => Some(4),
            StatusFilter::Pending => Some(0),
            StatusFilter::Graveyard => Some(-2),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SearchQuery {
    pub text: String,
    pub status: StatusFilter,
    /// Sets to skip (`page * PAGE_SIZE`).
    pub offset: usize,
}

/// One difficulty of a set, as the card's difficulty row shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct DiffInfo {
    pub name: String,
    pub stars: f64,
}

/// One beatmap set of a search answer: what lazer's `APIBeatmapSet` gives a card.
#[derive(Clone, Debug, PartialEq)]
pub struct SetCard {
    pub id: u64,
    pub title: String,
    pub title_unicode: String,
    pub artist: String,
    pub artist_unicode: String,
    pub creator: String,
    /// osu!web's word: `ranked`, `loved`, `graveyard`, ...
    pub status: String,
    pub play_count: u64,
    pub favourite_count: u64,
    /// `ranked_date`, else `submitted_date`, as written (`2026-11-18T14:07:34Z`).
    pub date: Option<String>,
    pub cover_url: Option<String>,
    pub video: bool,
    pub storyboard: bool,
    pub explicit: bool,
    pub bpm: f64,
    /// the osu!standard difficulties, easiest first
    pub difficulties: Vec<DiffInfo>,
}

impl SetCard {
    /// lazer: `RomanisableString(unicode, romanised)` with `ShowUnicode`.
    pub fn title(&self, unicode: bool) -> &str {
        if unicode && !self.title_unicode.is_empty() { &self.title_unicode } else { &self.title }
    }

    pub fn artist(&self, unicode: bool) -> &str {
        if unicode && !self.artist_unicode.is_empty() { &self.artist_unicode } else { &self.artist }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SearchPage {
    pub cards: Vec<SetCard>,
    /// The page was full: another one may follow.
    pub more: bool,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawSet {
    id: u64,
    title: String,
    title_unicode: String,
    artist: String,
    artist_unicode: String,
    creator: String,
    status: String,
    play_count: u64,
    favourite_count: u64,
    ranked_date: Option<String>,
    submitted_date: Option<String>,
    covers: RawCovers,
    video: bool,
    storyboard: bool,
    nsfw: bool,
    bpm: f64,
    beatmaps: Vec<RawDiff>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawCovers {
    list: Option<String>,
    #[serde(rename = "list@2x")]
    list2x: Option<String>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct RawDiff {
    version: String,
    mode_int: i32,
    difficulty_rating: f64,
}

/// Parses the search answer. A set with no osu!standard difficulty is dropped (the listing is osu!standard only).
pub fn parse_search(json: &[u8]) -> Result<Vec<SetCard>, MirrorError> {
    let raw: Vec<RawSet> = serde_json::from_slice(json).map_err(|e| MirrorError::Parse(e.to_string()))?;
    Ok(raw
        .into_iter()
        .filter_map(|r| {
            let mut difficulties: Vec<DiffInfo> =
                r.beatmaps.iter().filter(|b| b.mode_int == 0).map(|b| DiffInfo { name: b.version.clone(), stars: b.difficulty_rating }).collect();
            if difficulties.is_empty() || r.id == 0 {
                return None;
            }
            difficulties.sort_by(|a, b| a.stars.total_cmp(&b.stars));
            Some(SetCard {
                id: r.id,
                title: r.title,
                title_unicode: r.title_unicode,
                artist: r.artist,
                artist_unicode: r.artist_unicode,
                creator: r.creator,
                status: r.status,
                play_count: r.play_count,
                favourite_count: r.favourite_count,
                date: r.ranked_date.or(r.submitted_date),
                cover_url: r.covers.list.or(r.covers.list2x),
                video: r.video,
                storyboard: r.storyboard,
                explicit: r.nsfw,
                bpm: r.bpm,
                difficulties,
            })
        })
        .collect())
}

/// Percent-encodes `s` for a query string (RFC 3986 unreserved characters stay).
pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// The picture hosts a cover may come from (the mirror names them in its answer; nothing else is fetched).
fn cover_url_allowed(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else { return false };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host == "ppy.sh" || host.ends_with(".ppy.sh")
}

/// A file name for a downloaded set: `<id> <artist> - <title>`, with what Windows cannot take in a name replaced.
pub fn file_stem(card: &SetCard) -> String {
    let raw = format!("{} {} - {}", card.id, card.artist, card.title);
    let clean: String = raw.chars().map(|c| if c.is_control() || r#"<>:"/\|?*"#.contains(c) { '_' } else { c }).collect();
    let clean: String = clean.trim_matches(|c| c == '.' || c == ' ').chars().take(100).collect();
    if clean.is_empty() { card.id.to_string() } else { clean }
}

// ---- the client ----

/// How far a download is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub got: u64,
    pub total: Option<u64>,
}

/// The mirror client: a transport, a base URL and the "downloads on" switch.
#[derive(Clone)]
pub struct Mirror {
    http: Arc<dyn Http>,
    base: String,
    enabled: Arc<AtomicBool>,
}

impl Mirror {
    /// `enabled` is the setting itself: flipping it off stops every later request.
    pub fn new(http: Arc<dyn Http>, base_url: &str, enabled: Arc<AtomicBool>) -> Mirror {
        Mirror { http, base: base_url.trim().trim_end_matches('/').to_string(), enabled }
    }

    fn gate(&self) -> Result<(), MirrorError> {
        if self.enabled.load(Ordering::Relaxed) { Ok(()) } else { Err(MirrorError::Disabled) }
    }

    fn check_base(&self) -> Result<(), MirrorError> {
        if self.base.starts_with("https://") || self.base.starts_with("http://") { Ok(()) } else { Err(MirrorError::BadUrl(self.base.clone())) }
    }

    /// The address of a search (public for the tests).
    pub fn search_url(&self, q: &SearchQuery) -> String {
        let mut url = format!("{}/api/v2/search?query={}&limit={}&offset={}&mode=0", self.base, percent_encode(q.text.trim()), PAGE_SIZE, q.offset);
        if let Some(n) = q.status.number() {
            url.push_str(&format!("&status={n}"));
        }
        url
    }

    pub fn download_url(&self, id: u64) -> String {
        format!("{}/d/{}n", self.base, id)
    }

    pub fn search(&self, q: &SearchQuery) -> Result<SearchPage, MirrorError> {
        self.gate()?;
        self.check_base()?;
        let resp = self.http.get(&self.search_url(q))?;
        if resp.status != 200 {
            return Err(MirrorError::Status(resp.status));
        }
        let mut body = Vec::new();
        // a search answer is a few hundred KB at most
        resp.body.take(16 * 1024 * 1024).read_to_end(&mut body).map_err(|e| MirrorError::Network(e.to_string()))?;
        let all = parse_search(&body)?;
        let more = raw_count_hint(&body) >= PAGE_SIZE;
        Ok(SearchPage { cards: all, more })
    }

    /// The bytes of a cover picture (`url` is the one the search answer named).
    pub fn fetch_cover(&self, url: &str) -> Result<Vec<u8>, MirrorError> {
        self.gate()?;
        if !cover_url_allowed(url) {
            return Err(MirrorError::BadUrl(url.to_string()));
        }
        let resp = self.http.get(url)?;
        if resp.status != 200 {
            return Err(MirrorError::Status(resp.status));
        }
        let mut body = Vec::new();
        resp.body.take(8 * 1024 * 1024).read_to_end(&mut body).map_err(|e| MirrorError::Network(e.to_string()))?;
        Ok(body)
    }

    /// Downloads set `id` to `<dir>/<stem>.osz`: written to `<stem>.osz.part` first and renamed when the whole archive is there, so a
    /// cut-off or cancelled download leaves nothing under the final name (and the `.part` file is removed).
    pub fn download(&self, id: u64, dir: &Path, stem: &str, cancel: &AtomicBool, mut progress: impl FnMut(Progress)) -> Result<PathBuf, MirrorError> {
        self.gate()?;
        self.check_base()?;
        std::fs::create_dir_all(dir).map_err(|e| MirrorError::Io(format!("{}: {e}", dir.display())))?;
        let part = dir.join(format!("{stem}.osz.part"));
        let dest = dir.join(format!("{stem}.osz"));
        let result = self.download_to(id, &part, cancel, &mut progress);
        match result {
            Ok(()) => {
                // std's rename replaces an existing file in one step on Windows (MOVEFILE_REPLACE_EXISTING) and on Unix, so a
                // failed rename leaves the old archive in place
                std::fs::rename(&part, &dest).map_err(|e| {
                    let _ = std::fs::remove_file(&part);
                    MirrorError::Io(format!("{}: {e}", dest.display()))
                })?;
                Ok(dest)
            }
            Err(e) => {
                let _ = std::fs::remove_file(&part);
                Err(e)
            }
        }
    }

    fn download_to(&self, id: u64, part: &Path, cancel: &AtomicBool, progress: &mut impl FnMut(Progress)) -> Result<(), MirrorError> {
        self.download_limited(id, part, cancel, progress, MAX_DOWNLOAD)
    }

    fn download_limited(&self, id: u64, part: &Path, cancel: &AtomicBool, progress: &mut impl FnMut(Progress), max: u64) -> Result<(), MirrorError> {
        let resp = self.http.get(&self.download_url(id))?;
        if resp.status != 200 {
            return Err(MirrorError::Status(resp.status));
        }
        let total = resp.content_length;
        // the announced length is a smaller cap when there is one: a body longer than it announced is refused too
        let limit = total.map_or(max, |t| t.min(max));
        if total.is_some_and(|t| t > max) {
            return Err(MirrorError::TooLarge { limit: max });
        }
        let mut body = resp.body;
        let mut file = std::fs::File::create(part).map_err(|e| MirrorError::Io(format!("{}: {e}", part.display())))?;
        let mut buf = vec![0u8; 64 * 1024];
        let mut got = 0u64;
        // the first bytes are held until four are there (or the body ends) so a short first read cannot fake "not a zip"
        let mut head: Vec<u8> = Vec::with_capacity(4);
        loop {
            if cancel.load(Ordering::Relaxed) || !self.enabled.load(Ordering::Relaxed) {
                return Err(MirrorError::Cancelled);
            }
            let n = match body.read(&mut buf) {
                Ok(n) => n,
                // the connection dropped part way: the same as a short body
                Err(e) if got > 0 || total.is_some() => {
                    let _ = e;
                    return Err(MirrorError::Truncated { got, expected: total.unwrap_or(got + 1) });
                }
                Err(e) => return Err(MirrorError::Network(e.to_string())),
            };
            if n == 0 {
                break;
            }
            if got + n as u64 > limit {
                return Err(MirrorError::TooLarge { limit });
            }
            let mut chunk = &buf[..n];
            if head.len() < 4 {
                let take = (4 - head.len()).min(chunk.len());
                head.extend_from_slice(&chunk[..take]);
                chunk = &chunk[take..];
                if head.len() < 4 {
                    got += take as u64;
                    continue;
                }
                // a zip starts with "PK"; an error page does not
                if &head[..2] != b"PK" {
                    return Err(MirrorError::NotAnArchive);
                }
                file.write_all(&head).map_err(|e| MirrorError::Io(format!("{}: {e}", part.display())))?;
                got += take as u64;
            }
            file.write_all(chunk).map_err(|e| MirrorError::Io(format!("{}: {e}", part.display())))?;
            got += chunk.len() as u64;
            progress(Progress { got, total });
        }
        if head.len() < 4 {
            return Err(MirrorError::NotAnArchive);
        }
        file.flush().map_err(|e| MirrorError::Io(e.to_string()))?;
        drop(file);
        if got == 0 {
            return Err(MirrorError::NotAnArchive);
        }
        if let Some(expected) = total
            && got != expected
        {
            return Err(MirrorError::Truncated { got, expected });
        }
        Ok(())
    }
}

/// The largest archive accepted (the biggest real sets with video are a few hundred MB).
const MAX_DOWNLOAD: u64 = 2 << 30;

/// How many entries the raw answer has before the osu!standard filter (so a page of 30 sets with a few mania-only ones is still "full").
fn raw_count_hint(json: &[u8]) -> usize {
    serde_json::from_slice::<Vec<serde::de::IgnoredAny>>(json).map_or(0, |v| v.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Mutex;

    /// A transport with fixed answers that counts what was asked of it.
    struct Fake {
        calls: AtomicUsize,
        urls: Mutex<Vec<String>>,
        status: u16,
        body: Vec<u8>,
        /// what `Content-Length` says (a cut-off answer announces more than it sends)
        announced: Option<u64>,
        /// the body fails after its bytes (a dropped connection)
        then_error: bool,
    }

    impl Fake {
        fn ok(body: &[u8]) -> Fake {
            Fake { calls: AtomicUsize::new(0), urls: Mutex::new(Vec::new()), status: 200, body: body.to_vec(), announced: Some(body.len() as u64), then_error: false }
        }
    }

    struct Broken(Cursor<Vec<u8>>);
    impl Read for Broken {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = self.0.read(buf)?;
            if n == 0 { Err(std::io::Error::new(std::io::ErrorKind::ConnectionReset, "reset")) } else { Ok(n) }
        }
    }

    impl Http for Fake {
        fn get(&self, url: &str) -> Result<HttpResponse, MirrorError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            self.urls.lock().unwrap().push(url.to_string());
            let body: Box<dyn Read + Send> = if self.then_error { Box::new(Broken(Cursor::new(self.body.clone()))) } else { Box::new(Cursor::new(self.body.clone())) };
            Ok(HttpResponse { status: self.status, content_length: self.announced, body })
        }
    }

    fn mirror(f: Arc<Fake>, on: bool) -> Mirror {
        Mirror::new(f, "https://mirror.test/", Arc::new(AtomicBool::new(on)))
    }

    /// Two sets shaped like the real answer (trimmed): the second has a mania difficulty only.
    const SEARCH: &str = r#"[
      {"id": 20820, "title": "Freedom Dreamer", "title_unicode": "Freedom Dreamer", "artist": "Chihara Minori", "artist_unicode": "茅原実里",
       "creator": "[Angel_Beats]", "status": "graveyard", "play_count": 1, "favourite_count": 7, "ranked_date": null,
       "submitted_date": "2014-03-10T16:31:10Z", "video": false, "storyboard": true, "nsfw": false, "bpm": 180,
       "covers": {"list": "https://assets.ppy.sh/beatmaps/20820/covers/list.jpg?1", "list@2x": "https://assets.ppy.sh/beatmaps/20820/covers/list@2x.jpg?1"},
       "beatmaps": [{"version": "Insane", "mode_int": 0, "difficulty_rating": 5.2}, {"version": "Easy", "mode_int": 0, "difficulty_rating": 1.4}, {"version": "4K", "mode_int": 3, "difficulty_rating": 3.0}]},
      {"id": 5, "title": "Only mania", "artist": "x", "creator": "y", "status": "ranked", "beatmaps": [{"version": "7K", "mode_int": 3, "difficulty_rating": 4.0}]}
    ]"#;

    #[test]
    fn a_search_answer_becomes_cards() {
        let f = Arc::new(Fake::ok(SEARCH.as_bytes()));
        let m = mirror(f.clone(), true);
        let page = m.search(&SearchQuery { text: "freedom dreamer".into(), status: StatusFilter::Ranked, offset: 30 }).unwrap();
        assert_eq!(page.cards.len(), 1, "a set with no osu!standard difficulty is left out");
        let c = &page.cards[0];
        assert_eq!((c.id, c.title.as_str(), c.artist.as_str(), c.creator.as_str()), (20820, "Freedom Dreamer", "Chihara Minori", "[Angel_Beats]"));
        assert_eq!((c.title(true), c.artist(true), c.artist(false)), ("Freedom Dreamer", "茅原実里", "Chihara Minori"));
        assert_eq!((c.play_count, c.favourite_count, c.status.as_str()), (1, 7, "graveyard"));
        assert_eq!(c.date.as_deref(), Some("2014-03-10T16:31:10Z"), "no ranked date: the submitted one");
        assert_eq!(c.cover_url.as_deref(), Some("https://assets.ppy.sh/beatmaps/20820/covers/list.jpg?1"));
        assert!(c.storyboard && !c.video);
        assert_eq!(c.difficulties.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["Easy", "Insane"], "osu!standard only, easiest first");
        assert!(!page.more, "two of thirty: the last page");
        let url = f.urls.lock().unwrap()[0].clone();
        assert_eq!(url, "https://mirror.test/api/v2/search?query=freedom%20dreamer&limit=30&offset=30&mode=0&status=1");
    }

    #[test]
    fn a_full_page_may_have_more() {
        let one = r#"{"id": 1, "title": "t", "artist": "a", "creator": "c", "beatmaps": [{"version": "v", "mode_int": 0, "difficulty_rating": 2.0}]}"#;
        let json = format!("[{}]", vec![one; PAGE_SIZE].join(","));
        let page = mirror(Arc::new(Fake::ok(json.as_bytes())), true).search(&SearchQuery::default()).unwrap();
        assert!(page.more);
    }

    #[test]
    fn a_bad_answer_is_an_error_not_a_panic() {
        let m = mirror(Arc::new(Fake::ok(b"<html>nope</html>")), true);
        assert!(matches!(m.search(&SearchQuery::default()), Err(MirrorError::Parse(_))));
        let f = Fake { status: 503, ..Fake::ok(b"") };
        assert_eq!(mirror(Arc::new(f), true).search(&SearchQuery::default()), Err(MirrorError::Status(503)));
    }

    fn zip_like(n: usize) -> Vec<u8> {
        let mut v = b"PK\x03\x04".to_vec();
        v.extend((0..n).map(|i| (i % 251) as u8));
        v
    }

    #[test]
    fn a_whole_download_lands_under_its_name_with_no_part_file() {
        let data = zip_like(200_000);
        let f = Arc::new(Fake::ok(&data));
        let dir = tempfile::tempdir().unwrap();
        let mut seen = Vec::new();
        let path = mirror(f.clone(), true).download(42, dir.path(), "42 a - b", &AtomicBool::new(false), |p| seen.push(p)).unwrap();
        assert_eq!(path, dir.path().join("42 a - b.osz"));
        assert_eq!(std::fs::read(&path).unwrap(), data);
        assert!(!dir.path().join("42 a - b.osz.part").exists());
        assert_eq!(seen.last().map(|p| p.got), Some(data.len() as u64));
        assert_eq!(f.urls.lock().unwrap()[0], "https://mirror.test/d/42n");
    }

    #[test]
    fn a_download_that_is_cut_off_leaves_nothing_behind() {
        let data = zip_like(10_000);
        let dir = tempfile::tempdir().unwrap();
        // the answer announces more than it sends
        let short = Fake { announced: Some(data.len() as u64 + 500), ..Fake::ok(&data) };
        let e = mirror(Arc::new(short), true).download(7, dir.path(), "7 x", &AtomicBool::new(false), |_| {}).unwrap_err();
        assert_eq!(e, MirrorError::Truncated { got: data.len() as u64, expected: data.len() as u64 + 500 });
        // the connection drops after the bytes
        let dropped = Fake { then_error: true, ..Fake::ok(&data) };
        let e = mirror(Arc::new(dropped), true).download(7, dir.path(), "7 x", &AtomicBool::new(false), |_| {}).unwrap_err();
        assert!(matches!(e, MirrorError::Truncated { .. }), "{e:?}");
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert!(left.is_empty(), "no .osz and no .part after a failed download: {left:?}");
    }

    #[test]
    fn a_failed_download_keeps_the_archive_that_was_there() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("9 a.osz"), b"old").unwrap();
        let bad = Fake { announced: Some(99_999), ..Fake::ok(&zip_like(100)) };
        assert!(mirror(Arc::new(bad), true).download(9, dir.path(), "9 a", &AtomicBool::new(false), |_| {}).is_err());
        assert_eq!(std::fs::read(dir.path().join("9 a.osz")).unwrap(), b"old");
    }

    /// A body that hands out one byte per read.
    struct OneByte(Cursor<Vec<u8>>);
    impl Read for OneByte {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            let n = 1.min(buf.len());
            self.0.read(&mut buf[..n])
        }
    }
    struct Slow(Vec<u8>, Option<u64>);
    impl Http for Slow {
        fn get(&self, _: &str) -> Result<HttpResponse, MirrorError> {
            Ok(HttpResponse { status: 200, content_length: self.1, body: Box::new(OneByte(Cursor::new(self.0.clone()))) })
        }
    }

    fn mirror_of(h: Arc<dyn Http>) -> Mirror {
        Mirror::new(h, "https://mirror.test/", Arc::new(AtomicBool::new(true)))
    }

    #[test]
    fn a_body_that_trickles_one_byte_per_read_is_still_a_zip() {
        let dir = tempfile::tempdir().unwrap();
        let data = zip_like(300);
        let path = mirror_of(Arc::new(Slow(data.clone(), Some(data.len() as u64)))).download(1, dir.path(), "1", &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), data);
        let e = mirror_of(Arc::new(Slow(b"<html>".to_vec(), None))).download(1, dir.path(), "2", &AtomicBool::new(false), |_| {}).unwrap_err();
        assert_eq!(e, MirrorError::NotAnArchive);
        let e = mirror_of(Arc::new(Slow(b"PK".to_vec(), None))).download(1, dir.path(), "3", &AtomicBool::new(false), |_| {}).unwrap_err();
        assert_eq!(e, MirrorError::NotAnArchive);
    }

    #[test]
    fn a_download_past_the_size_limit_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("x.part");
        let m = mirror_of(Arc::new(Slow(zip_like(500), None)));
        let e = m.download_limited(1, &part, &AtomicBool::new(false), &mut |_| {}, 100).unwrap_err();
        assert_eq!(e, MirrorError::TooLarge { limit: 100 });
        // announced larger than the limit: refused before reading
        let m = mirror_of(Arc::new(Slow(zip_like(50), Some(500))));
        assert_eq!(m.download_limited(1, &part, &AtomicBool::new(false), &mut |_| {}, 100).unwrap_err(), MirrorError::TooLarge { limit: 100 });
        // a body longer than it announced
        let m = mirror_of(Arc::new(Slow(zip_like(500), Some(200))));
        assert_eq!(m.download_limited(1, &part, &AtomicBool::new(false), &mut |_| {}, 1000).unwrap_err(), MirrorError::TooLarge { limit: 200 });
    }

    #[test]
    fn a_finished_download_replaces_an_existing_archive_in_place() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("5 a.osz"), b"old").unwrap();
        let data = zip_like(100);
        let path = mirror(Arc::new(Fake::ok(&data)), true).download(5, dir.path(), "5 a", &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!(std::fs::read(path).unwrap(), data);
    }

    #[test]
    fn an_error_page_is_not_an_archive() {
        let dir = tempfile::tempdir().unwrap();
        let e = mirror(Arc::new(Fake::ok(b"<html>rate limited</html>")), true).download(1, dir.path(), "1", &AtomicBool::new(false), |_| {}).unwrap_err();
        assert_eq!(e, MirrorError::NotAnArchive);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn a_cancelled_download_stops_and_cleans_up() {
        let dir = tempfile::tempdir().unwrap();
        let e = mirror(Arc::new(Fake::ok(&zip_like(1000))), true).download(1, dir.path(), "1", &AtomicBool::new(true), |_| {}).unwrap_err();
        assert_eq!(e, MirrorError::Cancelled);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    /// The setting is off: not one request, whatever is asked.
    #[test]
    fn nothing_is_sent_while_downloads_are_off() {
        let f = Arc::new(Fake::ok(SEARCH.as_bytes()));
        let m = mirror(f.clone(), false);
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(m.search(&SearchQuery::default()), Err(MirrorError::Disabled));
        assert_eq!(m.fetch_cover("https://assets.ppy.sh/x.jpg"), Err(MirrorError::Disabled));
        assert_eq!(m.download(1, dir.path(), "1", &AtomicBool::new(false), |_| {}), Err(MirrorError::Disabled));
        assert_eq!(f.calls.load(Ordering::SeqCst), 0);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn the_switch_is_read_at_every_request() {
        let f = Arc::new(Fake::ok(SEARCH.as_bytes()));
        let on = Arc::new(AtomicBool::new(true));
        let m = Mirror::new(f.clone(), "https://mirror.test", on.clone());
        assert!(m.search(&SearchQuery::default()).is_ok());
        on.store(false, Ordering::Relaxed);
        assert_eq!(m.search(&SearchQuery::default()), Err(MirrorError::Disabled));
        assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn covers_come_only_from_the_picture_host_over_https() {
        let f = Arc::new(Fake::ok(b"jpg"));
        let m = mirror(f.clone(), true);
        assert!(m.fetch_cover("https://assets.ppy.sh/beatmaps/1/covers/list.jpg").is_ok());
        for bad in ["http://assets.ppy.sh/a.jpg", "https://evil.example/a.jpg", "https://ppy.sh.evil.example/a.jpg", "file:///c:/x"] {
            assert!(matches!(m.fetch_cover(bad), Err(MirrorError::BadUrl(_))), "{bad}");
        }
        assert_eq!(f.calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_base_url_that_is_not_http_is_refused() {
        let f = Arc::new(Fake::ok(SEARCH.as_bytes()));
        let m = Mirror::new(f.clone(), "ftp://x", Arc::new(AtomicBool::new(true)));
        assert!(matches!(m.search(&SearchQuery::default()), Err(MirrorError::BadUrl(_))));
        assert_eq!(f.calls.load(Ordering::SeqCst), 0);
    }

    /// One real search and one real cover, to check the parser and the TLS setup against the live mirror.
    /// Not part of the normal run (the tests never touch the network): `cargo test -p osu-mirror -- --ignored live`.
    #[test]
    #[ignore = "network"]
    fn live_search_for_freedom() {
        let m = Mirror::new(Arc::new(UreqHttp::new()), DEFAULT_BASE_URL, Arc::new(AtomicBool::new(true)));
        let page = m.search(&SearchQuery { text: "freedom".into(), status: StatusFilter::Ranked, offset: 0 }).expect("search");
        println!("{} cards, more: {}; first: {:?}", page.cards.len(), page.more, page.cards.first());
        assert!(!page.cards.is_empty());
        let cover = m.fetch_cover(page.cards[0].cover_url.as_deref().expect("cover url")).expect("cover");
        println!("cover: {} bytes", cover.len());
        assert!(cover.starts_with(&[0xFF, 0xD8]), "a JPEG");
    }

    #[test]
    fn file_names_are_safe() {
        let c = SetCard { id: 3, title: "a/b:c?".into(), artist: "x*y".into(), ..parse_search(SEARCH.as_bytes()).unwrap()[0].clone() };
        assert_eq!(file_stem(&c), "3 x_y - a_b_c_");
        assert_eq!(percent_encode("a b&é"), "a%20b%26%C3%A9");
    }
}
