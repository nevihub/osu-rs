//! The search index a play lets go: it comes back the same, a search never waits in vain, and work for other sets is never used.
use super::super::carousel::Carousel;
use super::super::criteria::{FilterCriteria, OptionalTextFilter};
use super::super::synthetic::synthetic_library;
use super::*;
use std::sync::mpsc::{channel, Sender};

const QUERIES: [&str; 9] = ["", "dream", "blue ni", "mapper12", "lunatic", "stars>4", "artist=echo dive", "creator=mapper7 oni", "nothing-has-this"];

fn matches(slot: &mut IndexSlot, sets: &[SetInfo], term: &str) -> Vec<u64> {
    slot.get(sets).terms_bits(&[OptionalTextFilter::new(term)])
}

fn found(c: &mut Carousel, query: &str) -> (usize, String) {
    let mut f = FilterCriteria::new();
    f.apply_queries(query);
    c.filter(f);
    (c.matched_beatmaps, format!("{:?}", c.items.iter().map(|i| i.model).collect::<Vec<_>>()))
}

/// A rebuild that is held up until the sender speaks (or is dropped).
fn held_rebuild(slot: &mut IndexSlot, sets: &[SetInfo]) -> Sender<()> {
    let (go, wait) = channel();
    let sets = sets.to_vec();
    slot.building = Some(std::thread::spawn(move || {
        let _ = wait.recv();
        SearchIndex::new(&sets)
    }));
    go
}

#[test]
fn a_released_index_comes_back_with_the_same_results() {
    // over 1,000 sets: the folding is shared between threads
    let sets = synthetic_library(1500, 4);
    let mut kept = Carousel::new(sets.clone());
    let mut c = Carousel::new(sets);
    let want: Vec<_> = QUERIES.iter().map(|q| found(&mut kept, q)).collect();
    assert!(want[1].0 > 0 && want[5].0 > 0 && want[6].0 > 0 && want[8].0 == 0, "the queries tell the results apart");
    for start_rebuild in [true, false] {
        for (q, want) in QUERIES.iter().zip(&want) {
            c.release_index();
            assert!(!c.has_index());
            if start_rebuild {
                c.rebuild_index();
                assert!(c.has_index());
            }
            // typed at once: the rebuild may or may not be done; with none started the search makes the index
            assert!(found(&mut c, q) == *want, "{q:?}, rebuild started: {start_rebuild}");
        }
    }
}

#[test]
fn a_list_without_a_search_does_not_need_the_index() {
    let mut c = Carousel::new(synthetic_library(50, 3));
    c.release_index();
    assert_eq!(found(&mut c, "").0, 150);
    assert!(!c.has_index());
}

#[test]
fn a_search_waits_for_the_rebuild_under_way() {
    let sets = synthetic_library(200, 3);
    let mut slot = IndexSlot::new(&sets);
    let want = matches(&mut slot, &sets, "dream");
    slot.release();
    let go = held_rebuild(&mut slot, &sets);
    // asking again while it runs starts no second one
    let running = slot.building.as_ref().unwrap().thread().id();
    slot.rebuild(&sets);
    assert_eq!(slot.building.as_ref().unwrap().thread().id(), running);
    let later = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(30));
        go.send(()).unwrap();
    });
    assert_eq!(matches(&mut slot, &sets, "dream"), want);
    assert!(slot.ready.is_some() && slot.building.is_none());
    later.join().unwrap();
}

#[test]
fn a_rebuild_that_fails_is_made_up_for() {
    let sets = synthetic_library(200, 3);
    let mut slot = IndexSlot::new(&sets);
    let want = matches(&mut slot, &sets, "dream");
    slot.release();
    slot.building = Some(std::thread::spawn(|| panic!("a rebuild that fails, on purpose")));
    assert_eq!(matches(&mut slot, &sets, "dream"), want);
}

#[test]
fn another_play_or_library_forgets_a_stale_rebuild() {
    let old = synthetic_library(200, 3);
    let new: Vec<_> = synthetic_library(260, 3).split_off(60);
    assert_ne!(matches(&mut IndexSlot::new(&old), &old, "dream"), matches(&mut IndexSlot::new(&new), &new, "dream"));

    // another play starts while the rebuild runs: it is forgotten, and what comes after it is made afresh
    let mut slot = IndexSlot::new(&old);
    slot.release();
    let go = held_rebuild(&mut slot, &old);
    slot.release();
    assert!(!slot.wanted());
    slot.rebuild(&new);
    let want = matches(&mut IndexSlot::new(&new), &new, "dream");
    // the stale one is still held here, so this neither waited for it nor used it
    assert_eq!(matches(&mut slot, &new, "dream"), want);
    go.send(()).unwrap();
    assert_eq!(matches(&mut slot, &new, "dream"), want, "a late finish changes nothing");

    // a new library is a new carousel: the old one goes with its rebuild
    let mut c = Carousel::new(old);
    c.release_index();
    c.rebuild_index();
    c = Carousel::new(new.clone());
    let fresh = found(&mut Carousel::new(new), "dream");
    assert!(fresh.0 > 0 && found(&mut c, "dream") == fresh);
}
