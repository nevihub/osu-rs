use super::*;

/// A file waiting in the import queue is not deleted by the downloads clear.
#[test]
fn the_clear_keeps_files_waiting_for_the_import() {
    let tmp = tempfile::tempdir().unwrap();
    let (queued, other) = (tmp.path().join("queued.osk"), tmp.path().join("other.osk"));
    std::fs::write(&queued, b"x").unwrap();
    std::fs::write(&other, b"x").unwrap();
    QUEUE.lock().unwrap().push(queued.clone());
    let cleared = crate::skin_browser::clear_downloads(tmp.path());
    QUEUE.lock().unwrap().clear();
    assert_eq!(cleared.map(|c| c.0), Some(1));
    assert!(queued.exists() && !other.exists());
}
