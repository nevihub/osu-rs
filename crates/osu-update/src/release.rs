//! GitHub's releases JSON, and which release is an update.
//!
//! The API answer is `GET /repos/nevihub/osu-rs/releases`: an array of releases, each with `tag_name`, `draft`, `prerelease`, `html_url`
//! and `assets` (`name`, `size`, `browser_download_url` and, since 2025, `digest`: `"sha256:<hex>"`). `/releases/latest` is not used: it
//! skips pre-releases, and every release before 1.0 is a `-beta`.
//!
//! lazer: osu.Desktop/Updater/VelopackUpdateManager.cs `PerformUpdateCheck` (Velopack's `GithubSource` reads the same list and takes
//! the newest release of the chosen stream; `ReleaseStream.Tachyon` there is `prerelease: true`)

use crate::version::Version;
use serde_json::Value;

/// The asset an installed copy downloads.
pub const SETUP_ASSET: &str = "osu-rs-setup.exe";
/// The asset a portable copy downloads.
pub const PORTABLE_ASSET: &str = "osu-rs-portable.zip";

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
    pub fn asset_name(self) -> &'static str {
        match self {
            InstallKind::Installed => SETUP_ASSET,
            InstallKind::Portable => PORTABLE_ASSET,
        }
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
    pub version: Version,
    pub prerelease: bool,
    pub url: String,
    pub assets: Vec<Asset>,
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

/// The newest release of `stream` that is newer than `current` and carries the asset `kind` needs.
///
/// shortcut: never a downgrade. lazer allows one (`AllowVersionDowngrade`) when the release stream is switched to a lower one;
/// osu-rs only moves forward. Upgrade when there is a stable release to go back to.
pub fn pick_update(current: &Version, stream: Stream, releases: &[Release], kind: InstallKind) -> Option<Update> {
    releases
        .iter()
        .filter(|r| stream == Stream::Beta || !(r.prerelease || r.version.is_pre()))
        .filter(|r| r.version > *current)
        .filter_map(|r| r.assets.iter().find(|a| a.name == kind.asset_name()).map(|a| (r, a)))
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
             {{"name":"osu-rs-portable.zip","size":9,"browser_download_url":"https://x/zip","digest":null}}]}},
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
        let u = pick_update(&cur("2026.1206.1-beta"), Stream::Beta, &r, InstallKind::Installed).expect("update");
        assert_eq!(u.version, cur("2026.1208.0-beta"));
        assert_eq!(u.asset.url, "https://x/setup");
        assert_eq!(u.kind, InstallKind::Installed);
        let p = pick_update(&cur("2026.1206.1-beta"), Stream::Beta, &r, InstallKind::Portable).expect("update");
        assert_eq!(p.asset.name, PORTABLE_ASSET);
    }

    #[test]
    fn none_when_up_to_date_or_the_stream_excludes_betas_or_the_asset_is_missing() {
        let r = parse_releases(&json()).unwrap();
        assert!(pick_update(&cur("2026.1208.0-beta"), Stream::Beta, &r, InstallKind::Installed).is_none());
        assert!(pick_update(&cur("2027.0101.0-beta"), Stream::Beta, &r, InstallKind::Installed).is_none());
        assert!(pick_update(&cur("2026.1206.1-beta"), Stream::Release, &r, InstallKind::Installed).is_none(), "betas are not on the release stream");
        // the old release has no zip, and is not newer anyway; the new one has both
        assert!(pick_update(&cur("2026.1206.0-beta"), Stream::Beta, &parse_releases(&json()).unwrap()[1..], InstallKind::Portable).is_none());
    }

    #[test]
    fn one_release_object_and_garbage() {
        let one = format!(r#"{{"tag_name":"2026.1209.0","prerelease":false,"assets":[{{"name":"osu-rs-setup.exe","browser_download_url":"u","digest":"sha256:{HEX}"}}]}}"#);
        let r = parse_releases(&one).unwrap();
        let u = pick_update(&cur("2026.1208.0-beta"), Stream::Release, &r, InstallKind::Installed).expect("a stable release is newer than a beta");
        assert_eq!(u.tag, "2026.1209.0");
        assert!(parse_releases("not json").is_err());
        assert!(parse_releases("42").is_err());
        assert!(parse_releases(r#"{"message":"Not Found"}"#).unwrap().is_empty());
        // a digest that is not 64 hex digits is ignored, not trusted
        let bad = r#"[{"tag_name":"2026.1209.0","assets":[{"name":"a","browser_download_url":"u","digest":"sha256:abc"}]}]"#;
        assert_eq!(parse_releases(bad).unwrap()[0].assets[0].sha256, None);
    }
}
