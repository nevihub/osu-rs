//! The whole check and download against a fake web: nothing here touches the network.

use osu_update::http::{Http, HttpError};
use osu_update::release::InstallKind;
use osu_update::updater::{self, Config, Status, Updater};
use osu_update::{Stream, Version};
use sha2::{Digest, Sha256};
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const FILE: &[u8] = b"pretend this is osu-rs-setup.exe, 15 MB of it";

struct FakeWeb {
    list: Result<String, u16>,
    file: Vec<u8>,
    requests: AtomicUsize,
}

impl FakeWeb {
    fn new(list: Result<String, u16>) -> Arc<FakeWeb> {
        Arc::new(FakeWeb { list, file: FILE.to_vec(), requests: AtomicUsize::new(0) })
    }
}

impl Http for FakeWeb {
    fn get_text(&self, _url: &str, _limit: u64) -> Result<String, HttpError> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        self.list.clone().map_err(HttpError::Status)
    }
    fn download(&self, _url: &str, sink: &mut dyn Write, progress: &mut dyn FnMut(u64, Option<u64>) -> bool) -> Result<(), HttpError> {
        self.requests.fetch_add(1, Ordering::SeqCst);
        let mut sent = 0u64;
        for chunk in self.file.chunks(10) {
            sink.write_all(chunk).map_err(|e| HttpError::Write(e.to_string()))?;
            sent += chunk.len() as u64;
            if !progress(sent, Some(self.file.len() as u64)) {
                return Err(HttpError::Cancelled);
            }
        }
        Ok(())
    }
}

fn sha(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

/// The asset this host platform's installed copy downloads (the setup on Windows, the Linux zip on Linux).
fn asset() -> &'static str {
    InstallKind::Installed.asset_name()
}

fn list(digest: &str, size: usize) -> String {
    format!(
        r#"[{{"tag_name":"2026.1208.0-beta","prerelease":true,"assets":[
            {{"name":"{asset}","size":{size},"browser_download_url":"https://example.invalid/setup","digest":"sha256:{digest}"}}]}}]"#,
        asset = asset()
    )
}

fn cfg(dir: &std::path::Path) -> Config {
    let mut c = Config::new(Version::parse("2026.1206.1-beta").unwrap(), Stream::Beta, InstallKind::Installed);
    c.work_dir = dir.to_path_buf();
    c
}

fn run(web: &FakeWeb, c: &Config) -> Status {
    let status = Mutex::new(Status::Checking);
    updater::run(web, c, &status, &AtomicBool::new(false));
    status.lock().unwrap().clone()
}

#[test]
fn an_update_is_downloaded_verified_and_ready() {
    let d = tempfile::tempdir().unwrap();
    let web = FakeWeb::new(Ok(list(&sha(FILE), FILE.len())));
    let Status::Ready(r) = run(&web, &cfg(d.path())) else { panic!("not ready") };
    assert_eq!(r.version.to_string(), "2026.1208.0-beta");
    assert_eq!(std::fs::read(&r.file).unwrap(), FILE);
    assert!(!d.path().join("2026.1208.0-beta").join(format!("{}.part", asset())).exists());
    // a second run finds the verified file and does not download it again
    let before = web.requests.load(Ordering::SeqCst);
    let Status::Ready(_) = run(&web, &cfg(d.path())) else { panic!("not ready") };
    assert_eq!(web.requests.load(Ordering::SeqCst), before + 1, "only the list was asked for");
}

#[test]
fn a_digest_mismatch_is_rejected_and_nothing_is_kept() {
    let d = tempfile::tempdir().unwrap();
    let web = FakeWeb::new(Ok(list(&sha(b"something else"), FILE.len())));
    assert_eq!(run(&web, &cfg(d.path())), Status::Failed);
    let dir = d.path().join("2026.1208.0-beta");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "neither the file nor the .part is left");
    let c = cfg(d.path());
    let u = updater::check(web.as_ref(), &c).unwrap().unwrap();
    let e = updater::download(web.as_ref(), &c, &u, &AtomicBool::new(false), &mut |_, _| {}).unwrap_err();
    assert!(matches!(e, updater::UpdateError::DigestMismatch { .. }), "{e}");
}

#[test]
fn a_wrong_size_or_no_digest_is_rejected() {
    let d = tempfile::tempdir().unwrap();
    let web = FakeWeb::new(Ok(list(&sha(FILE), FILE.len() + 1)));
    assert_eq!(run(&web, &cfg(d.path())), Status::Failed);
    let none = format!(r#"[{{"tag_name":"2026.1208.0-beta","assets":[{{"name":"{}","browser_download_url":"u"}}]}}]"#, asset());
    let web = FakeWeb::new(Ok(none.to_string()));
    assert_eq!(run(&web, &cfg(d.path())), Status::Failed);
    assert_eq!(web.requests.load(Ordering::SeqCst), 1, "no digest: the file is not even downloaded");
}

#[test]
fn a_private_repository_and_a_dead_network_are_quiet_failures_and_no_news_is_up_to_date() {
    let d = tempfile::tempdir().unwrap();
    assert_eq!(run(&FakeWeb::new(Err(404)), &cfg(d.path())), Status::Failed);
    assert_eq!(run(&FakeWeb::new(Ok("{\"message\":\"Not Found\"}".into())), &cfg(d.path())), Status::UpToDate);
    assert_eq!(run(&FakeWeb::new(Ok("garbage".into())), &cfg(d.path())), Status::Failed);
    let mut c = cfg(d.path());
    c.current = Version::parse("2026.1208.0-beta").unwrap();
    assert_eq!(run(&FakeWeb::new(Ok(list(&sha(FILE), FILE.len()))), &c), Status::UpToDate);
}

#[test]
fn the_setting_off_makes_no_request_at_all() {
    let d = tempfile::tempdir().unwrap();
    let web = FakeWeb::new(Ok(list(&sha(FILE), FILE.len())));
    assert!(Updater::start(false, web.clone(), cfg(d.path())).is_none());
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert_eq!(web.requests.load(Ordering::SeqCst), 0);
}

#[test]
fn the_worker_thread_reaches_ready() {
    let d = tempfile::tempdir().unwrap();
    let web = FakeWeb::new(Ok(list(&sha(FILE), FILE.len())));
    let u = Updater::start(true, web, cfg(d.path())).expect("started");
    let t = std::time::Instant::now();
    while u.busy() && t.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(u.ready().is_some(), "{:?}", u.status());
}

const NOTES: &str = r#"[
    {"tag_name":"2026.1208.0-beta","name":"Second","published_at":"2026-12-08T00:00:00Z","body":"Fixes\n\n- **a** fix","prerelease":true,"assets":[]},
    {"tag_name":"2026.1210.0-beta","name":"First listed last","published_at":"2026-12-10T00:00:00Z","body":null,"prerelease":true,"assets":[]}
]"#;

#[test]
fn release_notes_come_from_the_releases_request_newest_first() {
    let web = FakeWeb::new(Ok(NOTES.to_string()));
    let notes = updater::fetch_release_notes(web.as_ref(), updater::RELEASES_URL).unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0].name, "First listed last");
    assert_eq!(notes[0].date, "2026-12-10");
    assert_eq!(notes[0].body, "");
    assert_eq!(notes[1].body, "Fixes\n\n- a fix");
    assert_eq!(web.requests.load(Ordering::SeqCst), 1);
}

#[test]
fn the_changelog_fetch_runs_in_the_background_and_reports_failure_quietly() {
    let web = FakeWeb::new(Ok(NOTES.to_string()));
    let f = osu_update::ReleaseNotesFetch::start(web, updater::RELEASES_URL.to_string());
    let t = std::time::Instant::now();
    while f.busy() && t.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(matches!(f.status(), osu_update::NotesStatus::Ready(ref n) if n.len() == 2), "{:?}", f.status());

    let down = FakeWeb::new(Err(404));
    let f = osu_update::ReleaseNotesFetch::start(down, updater::RELEASES_URL.to_string());
    let t = std::time::Instant::now();
    while f.busy() && t.elapsed().as_secs() < 10 {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(matches!(f.status(), osu_update::NotesStatus::Failed(_)), "{:?}", f.status());
}

#[test]
fn a_cancel_stops_the_download() {
    let d = tempfile::tempdir().unwrap();
    let web = FakeWeb::new(Ok(list(&sha(FILE), FILE.len())));
    let c = cfg(d.path());
    let u = updater::check(web.as_ref(), &c).unwrap().unwrap();
    let cancel = AtomicBool::new(false);
    let mut calls = 0;
    let e = updater::download(web.as_ref(), &c, &u, &cancel, &mut |_, _| {
        calls += 1;
        cancel.store(true, Ordering::Relaxed);
    })
    .unwrap_err();
    assert!(matches!(e, updater::UpdateError::Http(HttpError::Cancelled)), "{e}");
    assert_eq!(calls, 1);
}

#[test]
fn a_portable_copy_downloads_the_asset_for_this_platform() {
    // a release carrying every platform's asset: the download is the portable asset of the host
    // (osu-rs-portable.zip on Windows, osu-rs-linux.zip on Linux), whichever kind an installed copy would take
    let digest = sha(FILE);
    let all = format!(
        r#"[{{"tag_name":"2026.1208.0-beta","prerelease":true,"assets":[
            {{"name":"osu-rs-setup.exe","size":{size},"browser_download_url":"https://example.invalid/setup","digest":"sha256:{digest}"}},
            {{"name":"osu-rs-portable.zip","size":{size},"browser_download_url":"https://example.invalid/zip","digest":"sha256:{digest}"}},
            {{"name":"osu-rs-linux.zip","size":{size},"browser_download_url":"https://example.invalid/linux-zip","digest":"sha256:{digest}"}}]}}]"#,
        size = FILE.len()
    );
    let d = tempfile::tempdir().unwrap();
    let mut c = cfg(d.path());
    c.kind = InstallKind::Portable;
    let want = InstallKind::Portable.asset_name();
    let Status::Ready(r) = run(&FakeWeb::new(Ok(all)), &c) else { panic!("not ready") };
    assert_eq!(r.file.file_name().unwrap().to_str().unwrap(), want);
    assert_eq!(r.kind, InstallKind::Portable);
}

#[test]
fn old_downloads_are_cleaned() {
    let d = tempfile::tempdir().unwrap();
    for v in ["2026.1206.1-beta", "2026.1208.0-beta", "junk"] {
        std::fs::create_dir_all(d.path().join(v)).unwrap();
    }
    updater::clean_work_dir(d.path(), &Version::parse("2026.1206.1-beta").unwrap());
    assert!(!d.path().join("2026.1206.1-beta").exists());
    assert!(d.path().join("2026.1208.0-beta").exists(), "a newer download may still be wanted");
    assert!(d.path().join("junk").exists());
}
