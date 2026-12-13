//! GitHub's releases JSON, which release is an update, and the release notes the changelog panel lists.
//!
//! The API answer is `GET /repos/nevihub/osu-rs/releases`: an array of releases, each with `tag_name`, `name`, `published_at`, `body`,
//! `draft`, `prerelease`, `html_url` and `assets` (`name`, `size`, `browser_download_url` and, since 2025, `digest`: `"sha256:<hex>"`).
//! `/releases/latest` is not used: it skips pre-releases, and every release before 1.0 is a `-beta`.
//!
//! lazer: osu.Desktop/Updater/VelopackUpdateManager.cs `PerformUpdateCheck` (Velopack's `GithubSource` reads the same list and takes
//! the newest release of the chosen stream; `ReleaseStream.Tachyon` there is `prerelease: true`)

use crate::http::Http;
use crate::updater::lock;
use crate::version::Version;
use serde_json::Value;
use std::sync::{Arc, Mutex};

/// The asset an installed copy downloads.
pub const SETUP_ASSET: &str = "osu-rs-setup.exe";
/// The asset a portable copy downloads.
pub const PORTABLE_ASSET: &str = "osu-rs-portable.zip";
/// The asset a Linux copy downloads (there is no Linux installer; every Linux copy is the portable zip).
pub const LINUX_ASSET: &str = "osu-rs-linux.zip";
/// A signed macOS application bundle, replaced as one unit.
pub const MACOS_ASSET: &str = "osu-rs-macos.zip";

/// Which shipped build an asset is picked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Windows,
    Linux,
    MacOs,
}

impl Platform {
    pub fn host() -> Platform {
        if cfg!(target_os = "macos") {
            Platform::MacOs
        } else if cfg!(target_os = "linux") {
            Platform::Linux
        } else {
            Platform::Windows
        }
    }
}

/// lazer: `ReleaseStream` (`Lazer` and `Tachyon`): the stable releases, or those and the betas.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stream {
    Release,
    Beta,
}

/// Which copy is running, so which asset it needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InstallKind {
    /// Put there by `osu-rs-setup.exe` (Inno Setup's `unins000.exe` sits beside the exe).
    Installed,
    /// Unpacked from `osu-rs-portable.zip`, or anything else.
    Portable,
}

impl InstallKind {
    /// Only Windows has an installer. Other systems always take their native zip.
    pub fn asset_name_on(self, platform: Platform) -> &'static str {
        match platform {
            Platform::Windows => match self {
                InstallKind::Installed => SETUP_ASSET,
                InstallKind::Portable => PORTABLE_ASSET,
            },
            Platform::Linux => LINUX_ASSET,
            Platform::MacOs => MACOS_ASSET,
        }
    }

    pub fn asset_name(self) -> &'static str {
        self.asset_name_on(Platform::host())
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: Option<u64>,
    /// Lower-case hex of the asset's SHA-256, from the `digest` field; `None` when GitHub gave none.
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    /// The release's title (`name`); empty when GitHub gives none.
    pub name: String,
    /// `published_at` as given (`2026-12-10T12:34:56Z`); empty when absent.
    pub published_at: String,
    /// The release notes as written (`body`, Markdown); empty when absent or null.
    pub body: String,
    pub version: Version,
    pub prerelease: bool,
    pub url: String,
    pub assets: Vec<Asset>,
}

/// One release as the changelog panel lists it: the version, its title, the day it came out (`YYYY-MM-DD`, empty when GitHub gave
/// no date) and its notes as plain text (see [`markdown_to_plain`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReleaseNote {
    pub version: Version,
    pub tag: String,
    pub name: String,
    pub date: String,
    pub body: String,
    pub prerelease: bool,
}

/// An update the check found: the release and the asset this copy downloads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    pub tag: String,
    pub asset: Asset,
    pub kind: InstallKind,
}

/// Why the answer was not usable.
#[derive(Debug, thiserror::Error)]
pub enum ParseError {
    #[error("the releases answer is not JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("the releases answer is neither a release nor a list of them")]
    Shape,
}

fn parse_digest(s: &str) -> Option<String> {
    let hex = s.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit())).then(|| hex.to_ascii_lowercase())
}

fn parse_release(v: &Value) -> Option<Release> {
    if v.get("draft").and_then(Value::as_bool).unwrap_or(false) {
        return None;
    }
    let tag = v.get("tag_name")?.as_str()?.to_string();
    let version = Version::parse(&tag)?;
    let assets = v
        .get("assets")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|a| {
                    Some(Asset {
                        name: a.get("name")?.as_str()?.to_string(),
                        url: a.get("browser_download_url")?.as_str()?.to_string(),
                        size: a.get("size").and_then(Value::as_u64),
                        sha256: a.get("digest").and_then(Value::as_str).and_then(parse_digest),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Release {
        tag,
        name: v.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
        published_at: v.get("published_at").and_then(Value::as_str).unwrap_or_default().to_string(),
        body: v.get("body").and_then(Value::as_str).unwrap_or_default().to_string(),
        version,
        prerelease: v.get("prerelease").and_then(Value::as_bool).unwrap_or(false),
        url: v.get("html_url").and_then(Value::as_str).unwrap_or_default().to_string(),
        assets,
    })
}

/// The releases in an answer (a list, or one release); drafts and tags that are not versions are skipped.
pub fn parse_releases(json: &str) -> Result<Vec<Release>, ParseError> {
    let v: Value = serde_json::from_str(json)?;
    match &v {
        Value::Array(a) => Ok(a.iter().filter_map(parse_release).collect()),
        Value::Object(_) => Ok(parse_release(&v).into_iter().collect()),
        _ => Err(ParseError::Shape),
    }
}

/// The date of a release: the first ten characters of `published_at` (`2026-12-10` of `2026-12-10T12:34:56Z`), or the whole
/// string when it is shorter.
fn date_of(published_at: &str) -> String {
    published_at.chars().take(10).collect()
}

/// The releases as changelog entries, newest version first (GitHub already lists them that way; the sort only guarantees it).
/// Drafts and tags that are not versions are already gone (see [`parse_releases`]).
pub fn release_notes(releases: &[Release]) -> Vec<ReleaseNote> {
    let mut notes: Vec<ReleaseNote> = releases
        .iter()
        .map(|r| ReleaseNote {
            version: r.version.clone(),
            tag: r.tag.clone(),
            name: r.name.clone(),
            date: date_of(&r.published_at),
            body: markdown_to_plain(&r.body),
            prerelease: r.prerelease,
        })
        .collect();
    notes.sort_by(|a, b| b.version.cmp(&a.version));
    notes
}

/// How much of the releases answer is read (the `per_page=15` list is far smaller).
pub(crate) const RELEASES_LIMIT: u64 = 4 * 1024 * 1024;

/// `GET /releases`, parsed: the one request behind both the update check (`crate::updater::check`) and the notes fetch below.
pub fn fetch_releases(http: &dyn Http, releases_url: &str) -> Result<Vec<Release>, crate::updater::UpdateError> {
    Ok(parse_releases(&http.get_text(releases_url, RELEASES_LIMIT)?)?)
}

/// `GET /releases`, as the changelog panel lists it: every release (drafts aside), newest first, with plain-text notes.
/// The same request and TLS setup as the update check; the caller runs it on a worker thread (see [`ReleaseNotesFetch`]).
pub fn fetch_release_notes(http: &dyn Http, releases_url: &str) -> Result<Vec<ReleaseNote>, crate::updater::UpdateError> {
    Ok(release_notes(&fetch_releases(http, releases_url)?))
}

/// What a background release-notes fetch reports.
#[derive(Clone, Debug, PartialEq)]
pub enum NotesStatus {
    Loading,
    Ready(Vec<ReleaseNote>),
    /// The request or the answer failed; the message is for the log, the panel shows its own line.
    Failed(String),
}

/// A running (or finished) release-notes fetch. Dropping it does not stop the thread; the result is simply never read.
#[derive(Clone)]
pub struct ReleaseNotesFetch {
    status: Arc<Mutex<NotesStatus>>,
}

impl ReleaseNotesFetch {
    /// Starts the fetch on a worker thread, so opening the changelog never blocks a frame. The host polls [`Self::status`]
    /// and keeps the `Ready` list for the session.
    pub fn start(http: Arc<dyn Http>, releases_url: String) -> ReleaseNotesFetch {
        let f = ReleaseNotesFetch { status: Arc::new(Mutex::new(NotesStatus::Loading)) };
        let status = f.status.clone();
        let spawned = std::thread::Builder::new().name("osu-rs-changelog".into()).spawn(move || {
            let result = fetch_release_notes(http.as_ref(), &releases_url);
            *lock(&status) = match result {
                Ok(notes) => NotesStatus::Ready(notes),
                Err(e) => NotesStatus::Failed(e.to_string()),
            };
        });
        if let Err(e) = spawned {
            *lock(&f.status) = NotesStatus::Failed(e.to_string());
        }
        f
    }

    pub fn status(&self) -> NotesStatus {
        lock(&self.status).clone()
    }

    /// Whether the fetch is still going.
    pub fn busy(&self) -> bool {
        matches!(self.status(), NotesStatus::Loading)
    }
}

/// A release body as plain text: headings lose their `#`, bullets keep their `-`, links keep their text, and the bold, italic,
/// code and strikethrough markers go. Blank lines are kept (at most one in a row), so paragraphs stay readable.
///
/// shortcut: this is not a Markdown engine: tables, HTML and reference-style links stay as written. Upgrade when a release body
/// needs them.
pub fn markdown_to_plain(body: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    for raw in body.lines() {
        let mut line = raw.trim_end().to_string();
        let trimmed = line.trim();
        // a horizontal rule is a paragraph break, nothing more
        if trimmed.len() >= 3 && trimmed.bytes().all(|b| b == b'-' || b == b'*' || b == b'_' || b == b' ') && trimmed.bytes().any(|b| b == b'-' || b == b'*' || b == b'_') {
            if out.last().is_some_and(|l| !l.is_empty()) {
                out.push(String::new());
            }
            continue;
        }
        // blockquote markers
        while let Some(rest) = line.trim_start().strip_prefix("> ") {
            line = rest.to_string();
        }
        let mut text = line.trim_start().to_string();
        // headings: `# Title` -> `Title`
        if let Some(rest) = text.strip_prefix('#') {
            text = rest.trim_start_matches('#').trim_start().to_string();
        }
        // bullets and task lists keep a `-`
        for marker in ["- ", "* ", "+ "] {
            if let Some(rest) = text.strip_prefix(marker) {
                let rest = rest.strip_prefix("[ ] ").or_else(|| rest.strip_prefix("[x] ")).or_else(|| rest.strip_prefix("[X] ")).unwrap_or(rest);
                text = format!("- {rest}");
                break;
            }
        }
        let text = inline_plain(&text);
        // at most one blank line in a row, and none at the start
        if text.is_empty() {
            if out.last().is_some_and(|l| !l.is_empty()) {
                out.push(text);
            }
        } else {
            out.push(text);
        }
    }
    while out.last().is_some_and(|l| l.is_empty()) {
        out.pop();
    }
    out.join("\n")
}

/// `[text](url)` and `![alt](url)` become their text; `**`, `__`, `~~`, backticks and `*` emphasis markers are dropped.
fn inline_plain(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '!' && chars.peek() == Some(&'[') {
            continue;
        }
        if c == '[' {
            // collect to `](`, then skip to the `)`; without that shape the `[` is kept as written
            let mut text = String::new();
            let mut probe = chars.clone();
            let mut found = false;
            for p in probe.by_ref() {
                if p == ']' {
                    found = probe.peek() == Some(&'(');
                    break;
                }
                text.push(p);
            }
            if found {
                chars = probe;
                chars.next();
                for p in chars.by_ref() {
                    if p == ')' {
                        break;
                    }
                }
                out.push_str(&text);
                continue;
            }
        }
        if c == '*' || c == '`' {
            continue;
        }
        if c == '~' && chars.peek() == Some(&'~') {
            chars.next();
            continue;
        }
        if c == '_' && chars.peek() == Some(&'_') {
            // `__bold__`: drop the pair (a lone `_` in a word stays)
            chars.next();
            continue;
        }
        out.push(c);
    }
    out.trim_end().to_string()
}

/// The newest release of `stream` that is newer than `current` and carries the asset `kind` needs.
///
/// shortcut: never a downgrade. lazer allows one (`AllowVersionDowngrade`) when the release stream is switched to a lower one;
/// osu-rs only moves forward. Upgrade when there is a stable release to go back to.
pub fn pick_update(current: &Version, stream: Stream, releases: &[Release], kind: InstallKind) -> Option<Update> {
    // Release archives are architecture-specific. Never offer an incompatible binary to a local build.
    if !cfg!(any(all(target_os = "macos", target_arch = "aarch64"), all(any(windows, target_os = "linux"), target_arch = "x86_64"))) {
        return None;
    }
    pick_update_on(current, stream, releases, kind, Platform::host())
}

/// [`pick_update`] for a named platform instead of the host's, so all platforms' choices are testable anywhere.
pub fn pick_update_on(current: &Version, stream: Stream, releases: &[Release], kind: InstallKind, platform: Platform) -> Option<Update> {
    releases
        .iter()
        .filter(|r| stream == Stream::Beta || !(r.prerelease || r.version.is_pre()))
        .filter(|r| r.version > *current)
        .filter_map(|r| r.assets.iter().find(|a| a.name == kind.asset_name_on(platform)).map(|a| (r, a)))
        .max_by(|a, b| a.0.version.cmp(&b.0.version))
        .map(|(r, a)| Update { version: r.version.clone(), tag: r.tag.clone(), asset: a.clone(), kind })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HEX: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    fn json() -> String {
        format!(
            r#"[
          {{"tag_name":"2026.1210.0-beta","draft":true,"prerelease":true,"assets":[]}},
          {{"tag_name":"2026.1208.0-beta","draft":false,"prerelease":true,"html_url":"https://x/r2","assets":[
             {{"name":"osu-rs-setup.exe","size":15,"browser_download_url":"https://x/setup","digest":"sha256:{HEX}"}},
             {{"name":"osu-rs-portable.zip","size":9,"browser_download_url":"https://x/zip","digest":null}},
             {{"name":"osu-rs-linux.zip","size":11,"browser_download_url":"https://x/zip-linux","digest":"sha256:{HEX}"}}]}},
          {{"tag_name":"2026.1206.1-beta","draft":false,"prerelease":true,"assets":[
             {{"name":"osu-rs-setup.exe","size":14,"browser_download_url":"https://x/old"}}]}},
          {{"tag_name":"nightly","draft":false,"prerelease":false,"assets":[]}}
        ]"#
        )
    }

    fn cur(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn the_list_becomes_releases_without_drafts_or_odd_tags() {
        let r = parse_releases(&json()).unwrap();
        assert_eq!(r.iter().map(|r| r.tag.as_str()).collect::<Vec<_>>(), ["2026.1208.0-beta", "2026.1206.1-beta"]);
        assert_eq!(r[0].assets[0].sha256.as_deref(), Some(HEX));
        assert_eq!(r[0].assets[0].size, Some(15));
        assert_eq!(r[0].assets[1].sha256, None, "a null digest is no digest");
    }

    #[test]
    fn a_newer_beta_is_an_update_on_the_beta_stream() {
        let r = parse_releases(&json()).unwrap();
        let u = pick_update_on(&cur("2026.1206.1-beta"), Stream::Beta, &r, InstallKind::Installed, Platform::Windows).expect("update");
        assert_eq!(u.version, cur("2026.1208.0-beta"));
        assert_eq!(u.asset.url, "https://x/setup");
        assert_eq!(u.kind, InstallKind::Installed);
        let p = pick_update_on(&cur("2026.1206.1-beta"), Stream::Beta, &r, InstallKind::Portable, Platform::Windows).expect("update");
        assert_eq!(p.asset.name, PORTABLE_ASSET);
    }

    #[test]
    fn a_linux_copy_picks_the_zip_and_a_windows_copy_keeps_its_assets() {
        assert_eq!(InstallKind::Installed.asset_name_on(Platform::Windows), SETUP_ASSET);
        assert_eq!(InstallKind::Portable.asset_name_on(Platform::Windows), PORTABLE_ASSET);
        assert_eq!(InstallKind::Installed.asset_name_on(Platform::Linux), LINUX_ASSET);
        assert_eq!(InstallKind::Portable.asset_name_on(Platform::Linux), LINUX_ASSET);
        assert_eq!(InstallKind::Portable.asset_name(), InstallKind::Portable.asset_name_on(Platform::host()), "the host pick follows the host platform");

        let r = parse_releases(&json()).unwrap();
        for kind in [InstallKind::Installed, InstallKind::Portable] {
            let u = pick_update_on(&cur("2026.1206.1-beta"), Stream::Beta, &r, kind, Platform::Linux).expect("update");
            assert_eq!(u.asset.name, LINUX_ASSET, "{kind:?} on Linux");
            assert_eq!(u.asset.url, "https://x/zip-linux");
            assert_eq!(u.kind, kind);
        }
        // a release with only the Windows assets is no update for Linux, and the other way round
        let win_only: Vec<Release> = r.iter().map(|r| Release { assets: r.assets.iter().filter(|a| a.name != LINUX_ASSET).cloned().collect(), ..r.clone() }).collect();
        assert!(pick_update_on(&cur("2026.1206.1-beta"), Stream::Beta, &win_only, InstallKind::Portable, Platform::Linux).is_none());
        let linux_only: Vec<Release> = r.iter().map(|r| Release { assets: r.assets.iter().filter(|a| a.name == LINUX_ASSET).cloned().collect(), ..r.clone() }).collect();
        assert!(pick_update_on(&cur("2026.1206.1-beta"), Stream::Beta, &linux_only, InstallKind::Portable, Platform::Windows).is_none());
        assert!(pick_update_on(&cur("2026.1206.1-beta"), Stream::Beta, &linux_only, InstallKind::Installed, Platform::Windows).is_none());
        assert!(pick_update_on(&cur("2026.1206.1-beta"), Stream::Release, &r, InstallKind::Portable, Platform::Linux).is_none(), "betas are not on the release stream");
    }

    #[test]
    fn macos_requires_its_own_bundle_even_when_the_other_archives_are_available() {
        let mut r = parse_releases(&json()).unwrap();
        let v = cur("2026.1206.1-beta");
        assert!(pick_update_on(&v, Stream::Beta, &r, InstallKind::Portable, Platform::MacOs).is_none());
        let mut asset = r[0].assets[2].clone();
        asset.name = MACOS_ASSET.into();
        asset.url = "https://x/zip-macos".into();
        r[0].assets.push(asset);
        for kind in [InstallKind::Portable, InstallKind::Installed] {
            let update = pick_update_on(&v, Stream::Beta, &r, kind, Platform::MacOs).unwrap();
            assert_eq!(update.asset.url, "https://x/zip-macos");
            assert_eq!(update.asset.sha256.as_deref(), Some(HEX));
        }
        #[cfg(target_os = "macos")]
        assert_eq!(Platform::host(), Platform::MacOs);
    }

    #[test]
    fn none_when_up_to_date_or_the_stream_excludes_betas_or_the_asset_is_missing() {
        let r = parse_releases(&json()).unwrap();
        assert!(pick_update_on(&cur("2026.1208.0-beta"), Stream::Beta, &r, InstallKind::Installed, Platform::Windows).is_none());
        assert!(pick_update_on(&cur("2027.0101.0-beta"), Stream::Beta, &r, InstallKind::Installed, Platform::Windows).is_none());
        assert!(pick_update_on(&cur("2026.1206.1-beta"), Stream::Release, &r, InstallKind::Installed, Platform::Windows).is_none(), "betas are not on the release stream");
        // the old release has no zip, and is not newer anyway; the new one has both
        assert!(pick_update_on(&cur("2026.1206.0-beta"), Stream::Beta, &parse_releases(&json()).unwrap()[1..], InstallKind::Portable, Platform::Windows).is_none());
    }

    #[test]
    fn release_notes_are_newest_first_with_name_date_and_plain_body() {
        let body = "# What's new\n\n- **Faster** [select](https://example.invalid/select) and `skim`\n* a second fix\n\n> quoted __note__\n\n---\n\nDone ~~soon~~.";
        let json = format!(
            r#"[
          {{"tag_name":"2026.1206.1-beta","name":null,"published_at":"2026-12-06T01:02:03Z","body":null,"prerelease":true,"assets":[]}},
          {{"tag_name":"2026.1210.0-beta","name":"Winter update","published_at":"2026-12-10T12:34:56Z","body":{body:?},"prerelease":true,"assets":[]}},
          {{"tag_name":"2026.1211.0-beta","draft":true,"name":"Draft","published_at":"2026-12-11T00:00:00Z","body":"secret","prerelease":true,"assets":[]}}
        ]"#
        );
        let notes = release_notes(&parse_releases(&json).unwrap());
        assert_eq!(notes.len(), 2, "the draft is not listed");
        assert_eq!(notes[0].version, cur("2026.1210.0-beta"), "newest first, whatever the API order");
        assert_eq!(notes[0].name, "Winter update");
        assert_eq!(notes[0].date, "2026-12-10");
        assert!(notes[0].prerelease);
        assert_eq!(notes[0].body, "What's new\n\n- Faster select and skim\n- a second fix\n\nquoted note\n\nDone soon.");
        assert_eq!(notes[1].version, cur("2026.1206.1-beta"));
        assert_eq!(notes[1].name, "", "a null name is empty");
        assert_eq!(notes[1].body, "", "a null body is empty");
        assert!(parse_releases("not json").is_err());
    }

    #[test]
    fn markdown_becomes_readable_plain_text() {
        assert_eq!(markdown_to_plain("## Title\n\n- [ ] a task\n- [x] done\n\n![alt](https://x/i.png) kept"), "Title\n\n- a task\n- done\n\nalt kept");
        assert_eq!(markdown_to_plain("\n\n\ntext\n\n\n\nmore\n\n"), "text\n\nmore", "blank runs collapse to one");
        assert_eq!(markdown_to_plain(""), "");
        assert_eq!(markdown_to_plain("a [bracket] and snake_case stay"), "a [bracket] and snake_case stay");
    }

    #[test]
    fn one_release_object_and_garbage() {
        let one = format!(r#"{{"tag_name":"2026.1209.0","prerelease":false,"assets":[{{"name":"osu-rs-setup.exe","browser_download_url":"u","digest":"sha256:{HEX}"}}]}}"#);
        let r = parse_releases(&one).unwrap();
        let u = pick_update_on(&cur("2026.1208.0-beta"), Stream::Release, &r, InstallKind::Installed, Platform::Windows).expect("a stable release is newer than a beta");
        assert_eq!(u.tag, "2026.1209.0");
        assert!(parse_releases("not json").is_err());
        assert!(parse_releases("42").is_err());
        assert!(parse_releases(r#"{"message":"Not Found"}"#).unwrap().is_empty());
        // a digest that is not 64 hex digits is ignored, not trusted
        let bad = r#"[{"tag_name":"2026.1209.0","assets":[{"name":"a","browser_download_url":"u","digest":"sha256:abc"}]}]"#;
        assert_eq!(parse_releases(bad).unwrap()[0].assets[0].sha256, None);
    }
}
