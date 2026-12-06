//! The beatmap listing's network side: searches, cover pictures and downloads on worker threads, so the frame never waits on the network.
//! The overlay (`lazer_listing.rs`) sends jobs and polls [`Reply`]s once a frame.
//!
//! The mirror is behind `osu_mirror::Http`, so the tests here run on fixed answers and never touch the network (see `osu_mirror` for the
//! mirror, its API, terms and limits). Nothing here makes a request while the downloads setting is off: `Mirror` checks the switch first.
//!
//! A download is written to `<maps>/<id> <artist> - <title>.osz.part` and renamed when whole (a cut-off or failed one leaves no file),
//! then unpacked into the songs folder by `osu_library::import_osz_into`; the `.osz` stays in the maps folder.

use osu_mirror::{Mirror, MirrorError, Progress, SearchPage, SearchQuery};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Cover pictures fetched at the same time.
const COVER_WORKERS: usize = 3;

/// What a worker tells the overlay.
pub enum Reply {
    /// A search answer. `epoch` is the search it belongs to (an older one is ignored); `first`: the first page of it.
    Page { epoch: u64, first: bool, result: Result<SearchPage, String> },
    /// A cover picture decoded to RGBA.
    Cover { id: u64, width: u32, height: u32, rgba: Vec<u8> },
    /// A download's state.
    Download { id: u64, state: DownloadState },
}

#[derive(Clone, Debug, PartialEq)]
pub enum DownloadState {
    Downloading(f32),
    Importing,
    /// The set is unpacked in the songs folder.
    Imported,
    Failed(String),
}

struct DownloadJob {
    id: u64,
    stem: String,
}

pub struct Net {
    mirror: Mirror,
    replies: Sender<Reply>,
    covers: Sender<(u64, String)>,
    downloads: Sender<DownloadJob>,
    maps_dir: PathBuf,
    songs_dir: PathBuf,
}

impl Net {
    /// Starts the cover and download workers. `maps_dir` holds the downloaded `.osz` files, `songs_dir` the unpacked sets.
    pub fn new(mirror: Mirror, maps_dir: PathBuf, songs_dir: PathBuf) -> (Net, Receiver<Reply>) {
        let (replies, rx) = channel();
        let (covers, cover_rx) = channel::<(u64, String)>();
        let cover_rx = Arc::new(Mutex::new(cover_rx));
        for n in 0..COVER_WORKERS {
            let (m, tx, q) = (mirror.clone(), replies.clone(), Arc::clone(&cover_rx));
            let _ = std::thread::Builder::new().name(format!("listing-cover-{n}")).spawn(move || {
                loop {
                    // the lock is held only while waiting for a job
                    let job = q.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok((id, url)) = job else { break };
                    if let Ok(bytes) = m.fetch_cover(&url)
                        && let Ok(img) = image::load_from_memory(&bytes)
                    {
                        let rgba = img.to_rgba8();
                        let (width, height) = rgba.dimensions();
                        // a registered picture is at most a 1000 x 1000 atlas page
                        if width <= 1000 && height <= 1000 && tx.send(Reply::Cover { id, width, height, rgba: rgba.into_raw() }).is_err() {
                            break;
                        }
                    }
                }
            });
        }
        let (downloads, dl_rx) = channel::<DownloadJob>();
        {
            let (m, tx, maps, songs) = (mirror.clone(), replies.clone(), maps_dir.clone(), songs_dir.clone());
            let _ = std::thread::Builder::new().name("listing-download".into()).spawn(move || {
                while let Ok(job) = dl_rx.recv() {
                    run_download(&m, &tx, &maps, &songs, &job);
                }
            });
        }
        (Net { mirror, replies, covers, downloads, maps_dir, songs_dir }, rx)
    }

    pub fn maps_dir(&self) -> &PathBuf {
        &self.maps_dir
    }

    pub fn songs_dir(&self) -> &PathBuf {
        &self.songs_dir
    }

    /// Runs a search on its own thread.
    pub fn search(&self, epoch: u64, first: bool, query: SearchQuery) {
        let (m, tx) = (self.mirror.clone(), self.replies.clone());
        let _ = std::thread::Builder::new().name("listing-search".into()).spawn(move || {
            let result = m.search(&query).map_err(|e| e.to_string());
            let _ = tx.send(Reply::Page { epoch, first, result });
        });
    }

    pub fn cover(&self, id: u64, url: String) {
        let _ = self.covers.send((id, url));
    }

    pub fn download(&self, id: u64, stem: String) {
        let _ = self.downloads.send(DownloadJob { id, stem });
    }
}

fn run_download(m: &Mirror, tx: &Sender<Reply>, maps: &std::path::Path, songs: &std::path::Path, job: &DownloadJob) {
    let send = |state| {
        let _ = tx.send(Reply::Download { id: job.id, state });
    };
    send(DownloadState::Downloading(0.0));
    let mut last = (Instant::now(), 0.0f32);
    let cancel = AtomicBool::new(false);
    let result = m.download(job.id, maps, &job.stem, &cancel, |p: Progress| {
        if let Some(total) = p.total.filter(|t| *t > 0) {
            let f = (p.got as f64 / total as f64) as f32;
            // at most ten updates a second
            if f - last.1 >= 0.01 && last.0.elapsed() >= Duration::from_millis(100) {
                last = (Instant::now(), f);
                send(DownloadState::Downloading(f.min(0.99)));
            }
        }
    });
    match result {
        Ok(path) => {
            send(DownloadState::Importing);
            match osu_library::import_osz_into(songs, &path) {
                Ok(()) => send(DownloadState::Imported),
                Err(e) => {
                    // an archive that holds no osu!standard difficulty (or is damaged) is no use in the maps folder
                    let _ = std::fs::remove_file(&path);
                    send(DownloadState::Failed(short(&e.to_string())));
                }
            }
        }
        Err(e) => send(DownloadState::Failed(short(&reason(&e)))),
    }
}

fn reason(e: &MirrorError) -> String {
    match e {
        MirrorError::Truncated { .. } => "the download was cut off".to_string(),
        MirrorError::Disabled | MirrorError::Cancelled => "online downloads were turned off".to_string(),
        MirrorError::Status(404) => "the mirror does not have this map".to_string(),
        MirrorError::Status(429) => "the mirror is busy, try again later".to_string(),
        other => other.to_string(),
    }
}

/// One short line for a card.
fn short(s: &str) -> String {
    let one: String = s.lines().next().unwrap_or("").chars().take(70).collect();
    if one.is_empty() { "unknown error".into() } else { one }
}

#[cfg(test)]
mod tests {
    use super::*;
    use osu_mirror::{Http, HttpResponse};
    use std::io::{Cursor, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Fixed answers by address; counts every request.
    struct Fake {
        calls: AtomicUsize,
        routes: Vec<(&'static str, u16, Vec<u8>, Option<u64>)>,
    }

    impl Http for Fake {
        fn get(&self, url: &str) -> Result<HttpResponse, MirrorError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let (_, status, body, announced) = self.routes.iter().find(|(p, ..)| url.contains(p)).ok_or_else(|| MirrorError::Network(format!("no route for {url}")))?;
            Ok(HttpResponse { status: *status, content_length: announced.or(Some(body.len() as u64)), body: Box::new(Cursor::new(body.clone())) })
        }
    }

    fn osu_text() -> String {
        "osu file format v14\n\n[General]\nAudioFilename: Song.mp3\nMode: 0\n\n[Metadata]\nTitle:Fake Song\nArtist:Some Artist\nCreator:Mapper\nVersion:Easy\nBeatmapSetID:777\n\n[Events]\n//Background and Video events\n\n[TimingPoints]\n0,500,4,2,0,60,1,0\n\n[HitObjects]\n256,192,1000,1,0\n".to_string()
    }

    fn osz(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (name, data) in entries {
            z.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            z.write_all(data).unwrap();
        }
        z.finish().unwrap().into_inner()
    }

    fn net(fake: Arc<Fake>, on: bool, dir: &std::path::Path) -> (Net, Receiver<Reply>, Arc<AtomicBool>) {
        let sw = Arc::new(AtomicBool::new(on));
        let m = Mirror::new(fake, "https://mirror.test", Arc::clone(&sw));
        let (n, rx) = Net::new(m, dir.join("maps"), dir.join("songs"));
        (n, rx, sw)
    }

    fn drain_until_done(rx: &Receiver<Reply>) -> Vec<DownloadState> {
        let mut states = Vec::new();
        while let Ok(r) = rx.recv_timeout(Duration::from_secs(10)) {
            if let Reply::Download { state, .. } = r {
                let done = matches!(state, DownloadState::Imported | DownloadState::Failed(_));
                states.push(state);
                if done {
                    break;
                }
            }
        }
        states
    }

    #[test]
    fn a_download_is_imported_into_the_song_list() {
        let dir = tempfile::tempdir().unwrap();
        let archive = osz(&[("a.osu", osu_text().as_bytes()), ("Song.mp3", b"not really audio")]);
        let fake = Arc::new(Fake { calls: AtomicUsize::new(0), routes: vec![("/d/777n", 200, archive, None)] });
        let (n, rx, _) = net(fake, true, dir.path());
        n.download(777, "777 Some Artist - Fake Song".into());
        let states = drain_until_done(&rx);
        assert!(matches!(states.first(), Some(DownloadState::Downloading(_))), "{states:?}");
        assert!(states.contains(&DownloadState::Importing), "{states:?}");
        assert_eq!(states.last(), Some(&DownloadState::Imported), "{states:?}");
        // the archive is kept in the maps folder, with no half-written file next to it
        let kept: Vec<String> = std::fs::read_dir(dir.path().join("maps")).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(kept, ["777 Some Artist - Fake Song.osz"]);
        // the song list (a library opened on the songs folder, as the game reopens it) has the set
        let lib = osu_library::Library::open(None, &dir.path().join("songs")).unwrap();
        assert_eq!(lib.sets().len(), 1);
        assert_eq!(lib.sets()[0].title, "Fake Song");
        assert_eq!(lib.search("fake song").len(), 1);
    }

    #[test]
    fn a_cut_off_download_fails_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let archive = osz(&[("a.osu", osu_text().as_bytes())]);
        let announced = archive.len() as u64 + 1000;
        let fake = Arc::new(Fake { calls: AtomicUsize::new(0), routes: vec![("/d/5n", 200, archive, Some(announced))] });
        let (n, rx, _) = net(fake, true, dir.path());
        n.download(5, "5 x - y".into());
        let states = drain_until_done(&rx);
        assert_eq!(states.last(), Some(&DownloadState::Failed("the download was cut off".into())), "{states:?}");
        assert!(!states.contains(&DownloadState::Imported));
        assert_eq!(std::fs::read_dir(dir.path().join("maps")).map_or(0, |d| d.count()), 0, "no .osz and no .part");
        assert!(!dir.path().join("songs").exists() || std::fs::read_dir(dir.path().join("songs")).unwrap().count() == 0);
    }

    #[test]
    fn an_archive_with_no_standard_difficulty_is_not_kept() {
        let dir = tempfile::tempdir().unwrap();
        let mania = osu_text().replace("Mode: 0", "Mode: 3");
        let fake = Arc::new(Fake { calls: AtomicUsize::new(0), routes: vec![("/d/9n", 200, osz(&[("m.osu", mania.as_bytes())]), None)] });
        let (n, rx, _) = net(fake, true, dir.path());
        n.download(9, "9 mania".into());
        let states = drain_until_done(&rx);
        assert!(matches!(states.last(), Some(DownloadState::Failed(_))), "{states:?}");
        assert_eq!(std::fs::read_dir(dir.path().join("maps")).unwrap().count(), 0);
    }

    #[test]
    fn a_mirror_error_is_a_failed_card_not_a_hang() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(Fake { calls: AtomicUsize::new(0), routes: vec![("/d/404n", 404, b"nope".to_vec(), None)] });
        let (n, rx, _) = net(fake, true, dir.path());
        n.download(404, "404".into());
        let states = drain_until_done(&rx);
        assert_eq!(states.last(), Some(&DownloadState::Failed("the mirror does not have this map".into())));
    }

    #[test]
    fn a_search_reaches_the_overlay_as_a_page() {
        let dir = tempfile::tempdir().unwrap();
        let json = br#"[{"id": 1, "title": "T", "artist": "A", "creator": "C", "status": "ranked", "beatmaps": [{"version": "v", "mode_int": 0, "difficulty_rating": 3.0}]}]"#;
        let fake = Arc::new(Fake { calls: AtomicUsize::new(0), routes: vec![("/api/v2/search", 200, json.to_vec(), None)] });
        let (n, rx, _) = net(fake, true, dir.path());
        n.search(7, true, SearchQuery { text: "t".into(), ..Default::default() });
        let Ok(Reply::Page { epoch, first, result }) = rx.recv_timeout(Duration::from_secs(10)) else { panic!("no page") };
        assert_eq!((epoch, first), (7, true));
        assert_eq!(result.unwrap().cards[0].id, 1);
    }

    /// The setting is off: the workers are idle, nothing is asked of the network, whatever the overlay sends.
    #[test]
    fn no_request_is_made_while_the_setting_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let fake = Arc::new(Fake { calls: AtomicUsize::new(0), routes: vec![("/", 200, b"[]".to_vec(), None)] });
        let (n, rx, _) = net(Arc::clone(&fake), false, dir.path());
        n.search(1, true, SearchQuery::default());
        n.cover(1, "https://assets.ppy.sh/x.jpg".into());
        n.download(1, "1".into());
        let mut got = Vec::new();
        while let Ok(r) = rx.recv_timeout(Duration::from_millis(600)) {
            got.push(match r {
                Reply::Page { result, .. } => format!("page {result:?}"),
                Reply::Download { state, .. } => format!("download {state:?}"),
                Reply::Cover { .. } => "cover".into(),
            });
        }
        assert!(got.iter().any(|g| g.contains("online downloads are turned off")), "{got:?}");
        assert!(!got.iter().any(|g| g == "cover"));
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0, "{got:?}");
        assert!(!dir.path().join("maps").exists(), "no folder is made either");
    }
}
