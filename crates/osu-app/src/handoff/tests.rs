use super::*;

#[test]
fn encode_then_parse_round_trips_existing_files() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a b.osz");
    let b = dir.path().join("skin.OSK");
    std::fs::write(&a, b"x").unwrap();
    std::fs::write(&b, b"x").unwrap();
    assert_eq!(parse(&encode(&[a.clone(), b.clone()])), vec![a, b]);
}

#[test]
fn parse_drops_everything_that_is_not_an_importable_absolute_file() {
    let dir = tempfile::tempdir().unwrap();
    let ok = dir.path().join("ok.osz");
    let other = dir.path().join("note.txt");
    std::fs::write(&ok, b"x").unwrap();
    std::fs::write(&other, b"x").unwrap();
    let msg = format!("{}\r\n\nmissing.osz\n{}\n{}\n", ok.display(), other.display(), dir.path().join("gone.osk").display());
    assert_eq!(parse(&msg), vec![ok]);
    assert!(parse("").is_empty());
}

#[test]
fn launch_words_are_importable_only_when_all_are_files() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a.osz");
    std::fs::write(&a, b"x").unwrap();
    let a = a.to_string_lossy().into_owned();
    assert!(all_importable(std::slice::from_ref(&a)));
    assert!(!all_importable(&[]));
    assert!(!all_importable(&[a, "map.osu".into()]));
}

#[cfg(unix)]
#[test]
fn a_path_sent_through_the_socket_reaches_the_listener_and_a_second_owner_is_refused() {
    use std::sync::mpsc;
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let name = dir.path().join(format!("osu-rs-test-{}", std::process::id())).to_string_lossy().into_owned();
    let f = dir.path().join("sent.osz");
    std::fs::write(&f, b"x").unwrap();
    assert!(send_to(&name, std::slice::from_ref(&f)).is_err(), "nobody listens yet");
    let (tx, rx) = mpsc::channel();
    let _listener = start_on(&name, move |files| tx.send(files).unwrap()).unwrap();
    assert!(start_on(&name, |_| {}).is_err(), "the socket has one owner");
    send_to(&name, std::slice::from_ref(&f)).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f.clone()]);
    // A second launch right after the first still finds the socket.
    send_to(&name, std::slice::from_ref(&f)).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f]);
}

#[cfg(windows)]
#[test]
fn a_path_sent_through_the_pipe_reaches_the_listener_and_a_second_owner_is_refused() {
    use std::sync::mpsc;
    use std::time::Duration;
    let name = format!(r"\\.\pipe\osu-rs-test-{}", std::process::id());
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("sent.osz");
    std::fs::write(&f, b"x").unwrap();
    assert!(send_to(&name, std::slice::from_ref(&f)).is_err(), "nobody listens yet");
    let (tx, rx) = mpsc::channel();
    let _l = start_on(&name, move |files| tx.send(files).unwrap()).unwrap();
    assert!(start_on(&name, |_| {}).is_err(), "the pipe has one owner");
    send_to(&name, std::slice::from_ref(&f)).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f.clone()]);
    // A second launch right after the first still finds the pipe.
    send_to(&name, std::slice::from_ref(&f)).unwrap();
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f]);
}

#[test]
fn instance_names_key_on_the_user_and_the_data_folder() {
    #[cfg(windows)]
    {
        let a = pipe_name_for(Some(Path::new(r"C:\players\nevi\AppData\Roaming\osu-rs")), "nevi");
        let same_other_case = pipe_name_for(Some(Path::new(r"c:\PLAYERS\nevi\appdata\roaming\OSU-RS")), "nevi");
        let other_folder = pipe_name_for(Some(Path::new(r"C:\temp\trial\osu-rs")), "nevi");
        let other_user = pipe_name_for(Some(Path::new(r"C:\players\nevi\AppData\Roaming\osu-rs")), "someone");
        assert_eq!(a, same_other_case, "the same folder under another spelling is the same instance");
        assert_ne!(a, other_folder, "a trial copy on a temp data folder does not block the installed game");
        assert_ne!(a, other_user, "two users on one PC each get their own game");
        assert_eq!(pipe_name_for(None, "ne vi!"), pipe_name_for(None, "nevi"), "the user name is sanitized");
    }
    #[cfg(unix)]
    {
        let base = Path::new("/tmp");
        let a = socket_file(base, Some(Path::new("/home/nevi/.local/share/osu-rs")), "nevi");
        let other = socket_file(base, Some(Path::new("/tmp/trial/osu-rs")), "nevi");
        assert_ne!(a, other);
        assert_eq!(a, socket_file(base, Some(Path::new("/home/nevi/.local/share/osu-rs")), "nevi"));
    }
}

#[cfg(any(windows, unix))]
fn unique_name(tag: &str) -> String {
    // (each platform returns its own spelling below)
    #[cfg(windows)]
    return format!(r"\\.\pipe\osu-rs-test-{tag}-{}", std::process::id());
    #[cfg(unix)]
    return std::env::temp_dir().join(format!("osu-rs-test-{tag}-{}", std::process::id())).to_string_lossy().into_owned();
}

/// The whole claim on a dead name, a taken name, a bare launch and a dropped holder, on a name of its own.
#[cfg(any(windows, unix))]
#[test]
fn claim_takes_a_dead_name_hands_over_and_a_dropped_holder_frees_the_name() {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    let name = unique_name("claim");
    let dir = tempfile::tempdir().unwrap();
    let f = dir.path().join("sent.osz");
    std::fs::write(&f, b"x").unwrap();

    // Nobody there (a dead owner's name): this launch becomes the primary instance.
    let (tx, rx) = mpsc::channel();
    let primary = match claim_on(&name, &[], move |files| tx.send(files).unwrap()) {
        Claim::Primary(l) => l,
        Claim::HandedOver => panic!("no copy is running yet"),
        Claim::Unavailable => panic!("a free name is taken at once"),
    };
    // A second launch with a file hands it over and ends.
    match claim_on(&name, std::slice::from_ref(&f), |_| {}) {
        Claim::HandedOver => {}
        _ => panic!("the running copy takes the file"),
    }
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), vec![f.clone()]);
    // A bare second launch also hands over (with nothing) and ends; the running copy is not called.
    match claim_on(&name, &[], |_| {}) {
        Claim::HandedOver => {}
        _ => panic!("a bare second launch ends too"),
    }
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err(), "a bare launch brings no files");

    // Dropping the holder frees the name: the next launch becomes primary again (the old thread is
    // woken asynchronously, so this allows it a moment).
    drop(primary);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut freed = None;
    while Instant::now() < deadline {
        if let Claim::Primary(l) = claim_on(&name, &[], |_| {}) {
            freed = Some(l);
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(freed.is_some(), "the dropped holder's name is free again");
}

/// A file name with a line break would arrive as two names (one of them maybe another real file): it is not sent.
#[test]
fn a_name_with_a_line_break_is_not_handed_over() {
    let ok = std::path::PathBuf::from(if cfg!(windows) { r"C:\maps\a.osz" } else { "/maps/a.osz" });
    let bad = std::path::PathBuf::from(if cfg!(windows) { "C:\\skins\\Default.osk\nTrial.osk" } else { "/skins/Default.osk\nTrial.osk" });
    let msg = super::encode(&[ok.clone(), bad]);
    assert_eq!(msg, format!("{}\n", ok.display()));
}
