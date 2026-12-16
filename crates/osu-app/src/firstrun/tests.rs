include!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/test-support/skip.rs"));
use super::*;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// "Downloads" from the project's NuGet cache; refuses on demand. Never touches the network.
struct Disk {
    offline: AtomicBool,
    calls: AtomicUsize,
}

fn cached(p: &nuget::Package) -> PathBuf {
    let id = p.id.to_ascii_lowercase();
    crate::manifest_dir().join("../../.tools/dotnet-home/.nuget/packages").join(&id).join(p.version).join(format!("{id}.{}.nupkg", p.version))
}

impl Downloader for Disk {
    fn download(&self, url: &str, out: &mut dyn Write, progress: &mut dyn FnMut(u64, Option<u64>)) -> Result<(), String> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.offline.load(Ordering::SeqCst) {
            return Err("the connection failed (no internet connection?)".into());
        }
        let p = nuget::PACKAGES.iter().find(|p| p.url(nuget::NUGET_BASE) == url).ok_or("unknown url")?;
        let data = std::fs::read(cached(p)).map_err(|e| e.to_string())?;
        let mut done = 0;
        for c in data.chunks(1 << 20) {
            out.write_all(c).map_err(|e| e.to_string())?;
            done += c.len() as u64;
            progress(done, Some(data.len() as u64));
        }
        Ok(())
    }
}

fn working(stage: Stage, index: usize, done: u64, total: Option<u64>) -> Progress {
    Progress { stage, package: nuget::PACKAGES[index.min(1)].id, index, count: 2, done, total }
}

#[test]
fn progress_only_moves_forward_and_ends_below_one() {
    let k = nuget::PACKAGES;
    let g = k[0].approx_bytes;
    let steps = [
        working(Stage::Downloading, 0, 0, Some(g)),
        working(Stage::Downloading, 0, g / 2, Some(g)),
        working(Stage::Downloading, 0, g, Some(g)),
        working(Stage::Verifying, 0, 0, None),
        working(Stage::Unpacking, 0, 50, Some(100)),
        working(Stage::Unpacking, 0, 100, Some(100)),
        working(Stage::Downloading, 1, 0, Some(k[1].approx_bytes)),
        working(Stage::Unpacking, 1, 100, Some(100)),
        working(Stage::Extracting, 2, 0, None),
    ];
    let v: Vec<f32> = steps.iter().map(|p| overall(p, &k)).collect();
    assert!(v.windows(2).all(|w| w[0] <= w[1]), "{v:?}");
    assert_eq!(v[0], 0.0);
    assert!(*v.last().unwrap() < 1.0 && v[2] > 0.5, "{v:?}");
}

#[test]
fn the_status_line_names_the_package_and_the_sizes() {
    let k = nuget::PACKAGES;
    let line = status_line(&working(Stage::Downloading, 0, 59_100_000, Some(118_200_000)), &k);
    assert_eq!(line, "Downloading ppy.osu.Game.Resources 2026.1126.0: 59.1 MB of 118.2 MB");
    assert!(status_line(&working(Stage::Verifying, 1, 0, None), &k).contains("ppy.osu.Framework"));
}

#[test]
fn wrap_breaks_at_spaces() {
    assert_eq!(wrap("aaa bbb ccc", 7), ["aaa bbb", "ccc"]);
    assert_eq!(wrap("", 7), Vec::<String>::new());
    assert_eq!(wrap("longerthanwidth x", 4), ["longerthanwidth", "x"]);
}

#[test]
fn the_error_wraps_to_the_window_width_including_long_words() {
    // A narrow window at this font size fits far fewer characters than the old fixed 90.
    let narrow = wrap_width_chars(640.0, 17.0);
    let wide = wrap_width_chars(1920.0, 17.0);
    assert!(narrow < 90 && wide > narrow, "narrow {narrow}, wide {wide}");
    assert_eq!(wrap_width_chars(0.0, 17.0), 10, "a degenerate window still wraps");
    // A URL is one long word: it is broken so no line exceeds the width.
    let url = "cannot download http://127.0.0.1:9/ppy.osu.game.resources/2026.1126.0/ppy.osu.game.resources.2026.1126.0.nupkg: refused";
    let lines = wrap_to(url, narrow);
    assert!(lines.iter().all(|l| l.chars().count() <= narrow), "{lines:?}");
    assert!(lines.len() > wrap_to(url, wide).len(), "the same error takes more lines in the narrower window");
    // The failed scene itself draws more lines in the narrow window than in the wide one.
    let k = nuget::PACKAGES;
    let failed = |size: (f32, f32)| scene(&Phase::Failed { error: url.into(), advice: "Check the internet connection." }, &k, size, 0.0, None);
    assert!(failed((640.0, 720.0)).len() > failed((1920.0, 720.0)).len());
}

#[test]
fn both_screens_draw_something_that_changes_with_the_state() {
    let k = nuget::PACKAGES;
    let size = (1280.0, 720.0);
    let early = scene(&Phase::Working(working(Stage::Downloading, 0, 0, None)), &k, size, 0.3, None);
    let half = scene(&Phase::Working(working(Stage::Downloading, 0, 59_000_000, Some(118_000_000))), &k, size, 0.3, None);
    let failed = scene(&Phase::Failed { error: "cannot download https://x: no route to host".into(), advice: "Check the internet connection." }, &k, size, 0.3, None);
    assert!(early.len() > 4 && half.len() > 4 && failed.len() > 4);
    // A known length draws a fill on top of the track; an unknown one draws the sweeping piece: both add a rect.
    assert_eq!(early.len(), half.len());
    assert!(!failed.is_empty());
    // A degenerate window must not panic.
    let _ = scene(&Phase::Done, &k, (1.0, 1.0), 0.0, None);
}

#[test]
#[cfg_attr(not(windows), ignore = "needs the ppy.osu.Game.Resources and ppy.osu.Framework packages in the local NuGet cache (.tools/dotnet-home), which only exists on the Windows PC; without it the test's skipped! guard fails")]
fn offline_fails_with_advice_and_a_retry_with_a_connection_finishes() {
    let p = nuget::PACKAGES[0];
    if !cached(&p).is_file() || !cached(&nuget::PACKAGES[1]).is_file() {
        skipped!("the NuGet cache has no packages ({})", cached(&p).display());
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("lazer-resources");
    let dl = Arc::new(Disk { offline: AtomicBool::new(true), calls: AtomicUsize::new(0) });
    let mut job = Job::start(root.clone(), nuget::NUGET_BASE.into(), nuget::PACKAGES.to_vec(), dl.clone());
    job.wait();
    let Phase::Failed { error, advice } = job.phase() else { panic!("{:?}", job.phase()) };
    assert!(error.contains("no internet connection") && advice.contains("internet connection"), "{error} / {advice}");
    assert!(!root.join("stamp.txt").exists(), "a failed download leaves no cache");

    dl.offline.store(false, Ordering::SeqCst);
    let mut job = Job::start(root.clone(), nuget::NUGET_BASE.into(), nuget::PACKAGES.to_vec(), dl.clone());
    job.wait();
    assert_eq!(job.phase(), Phase::Done);
    assert!(nuget::cache_is_current(&root, &nuget::PACKAGES));
    assert!(root.join("lazer").join("Textures.Menu.logo.png").is_file() || std::fs::read_dir(root.join("lazer")).unwrap().count() > 400);
}

#[test]
fn the_speed_line_shows_the_rate_and_the_time_left() {
    let k = nuget::PACKAGES;
    let mut r = Rate::default();
    r.record(0.0, 0);
    assert_eq!(r.bytes_per_s(), None, "one sample has no speed");
    r.record(2.0, 2_000_000);
    assert_eq!(r.bytes_per_s(), Some(1_000_000.0));
    let p = working(Stage::Downloading, 0, 2_000_000, Some(118_000_000));
    let line = speed_line(&p, &k, r.bytes_per_s()).unwrap();
    assert_eq!(line, "1.0 MB/s, about 2 minutes left");
    let near_end = working(Stage::Downloading, 1, 2_000_000, Some(2_700_000));
    let line = speed_line(&near_end, &k, Some(2_000_000.0)).unwrap();
    assert_eq!(line, "2.0 MB/s, about 5 s left");
    assert_eq!(speed_line(&working(Stage::Verifying, 0, 0, None), &k, Some(1.0)), None);
    // A retry starts from zero bytes: the old samples go.
    r.record(3.0, 0);
    assert_eq!(r.bytes_per_s(), None);
}

#[test]
fn setup_and_retry_show_the_project_logo_before_assets_arrive() {
    let logo = image::load_from_memory(include_bytes!("../../../../docs/brand/logo.png")).unwrap();
    let expected = logo.resize_exact(144, 144, image::imageops::FilterType::Triangle).into_rgba8();
    let mut renderer = pollster::block_on(Renderer::new_offscreen(1280, 720, Default::default())).unwrap();
    for phase in [
        Phase::Working(working(Stage::Downloading, 0, 0, None)),
        Phase::Failed { error: "Offline".into(), advice: "Check your connection." },
    ] {
        let s = scene(&phase, &nuget::PACKAGES, (1280., 720.), 0., None);
        renderer.render(&s).unwrap();
        let image = renderer.read_pixels().unwrap();
        // Compare the opaque artwork only. The background changes halfway down the logo.
        let mut samples = 0;
        let mut error = 0;
        for (x, y, pixel) in expected.enumerate_pixels().filter(|(_, _, p)| p[3] == 255) {
            let actual = image.get_pixel(568 + x, 164 + y);
            for channel in 0..3 {
                error += u64::from(pixel[channel].abs_diff(actual[channel]));
                samples += 1;
            }
        }
        assert!(samples > 0 && error < 5 * samples, "logo RGB error {error} over {samples} channels");
    }
}
