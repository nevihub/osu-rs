use super::*;
use std::hash::{BuildHasher, RandomState};

/// Lengths around the head's size and alignment, and characters of every UTF-8 length.
const TEXTS: [&str; 8] = ["", "a", "1234567", "12345678", "a title of a song", "\u{e9}", "\u{8a9e}\u{6b4c}", "\u{1f3b5} mixed \0 text"];

#[test]
fn a_text_is_one_word_and_so_is_none() {
    assert_eq!((size_of::<Text>(), size_of::<Option<Text>>()), (8, 8));
}

#[test]
fn a_text_reads_as_the_str_it_was_made_from() {
    let hash = RandomState::new();
    for s in TEXTS {
        let owned = s.to_owned();
        for t in [Text::from(s), Text::from(&owned), Text::from(owned.clone())] {
            assert_eq!((t.as_str(), &*t, t.len()), (s, s, s.len()));
            assert_eq!((format!("{t:?}"), format!("{t}"), format!("{t:>9}")), (format!("{s:?}"), s.to_owned(), format!("{s:>9}")));
            assert!(t == *s && t == s);
            assert_eq!(hash.hash_one(&t), hash.hash_one(s));
            assert_eq!(String::from(t), s);
        }
        for other in TEXTS {
            let (a, b) = (Text::from(s), Text::from(other));
            assert_eq!((a == b, a.cmp(&b), a.partial_cmp(&b)), (s == other, s.cmp(other), s.partial_cmp(other)));
        }
    }
}

#[test]
fn a_clone_shares_the_text_and_outlives_it() {
    for s in TEXTS {
        let first = Text::from(s);
        let (second, third) = (first.clone(), Some(first.clone()));
        assert!(std::ptr::eq(first.as_ptr(), second.as_ptr()) && first == second);
        if !s.is_empty() {
            assert_eq!(first.head().count.load(Ordering::Relaxed), 3);
        }
        drop(first);
        drop(third);
        assert_eq!(second, s);
    }
}

/// Every empty text is the static one, which is there however many were dropped.
#[test]
fn an_empty_text_is_never_freed() {
    for _ in 0..3 {
        let all = [Text::default(), Text::from(""), Text::from(String::new()), Text::default().clone()];
        assert!(all.iter().all(|t| std::ptr::eq(t.head(), &EMPTY) && t.is_empty()));
        assert_eq!(EMPTY.count.load(Ordering::Relaxed), 1);
    }
}

/// Threads clone, read and drop one text while its first holder lets go: the last of them frees it, whichever that is.
#[test]
fn threads_share_a_text_and_the_last_one_frees_it() {
    for s in ["shared", ""] {
        let text = Text::from(s);
        let threads: Vec<_> = (0..4)
            .map(|_| {
                let mine = text.clone();
                std::thread::spawn(move || (0..20).for_each(|_| assert_eq!(mine.clone(), s)))
            })
            .collect();
        drop(text);
        threads.into_iter().for_each(|t| t.join().unwrap());
    }
}
