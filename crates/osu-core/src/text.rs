//! Text that several places keep: a clone shares it.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{alloc::{Layout, alloc, dealloc, handle_alloc_error}, ptr::NonNull};

/// Text that never changes once made. A big library's titles, tags, names and hashes are held by the library and by song select:
/// a clone is a count, not a copy. An `Arc<str>` in one word: the length is with the text.
///
/// Invariant: this points to a [`Head`] followed by its `len` bytes of UTF-8, which nothing writes to. It is either
/// one [`layout`] block from [`alloc`] (holding one of its `count`), or the static [`EMPTY`] (never counted or freed).
pub struct Text(NonNull<Head>);

#[repr(C)]
struct Head {
    count: AtomicUsize,
    len: usize,
}

static EMPTY: Head = Head { count: AtomicUsize::new(1), len: 0 };

// SAFETY: as `Arc<str>`: the text is only read, the count is atomic, and the last holder, on any thread, frees the block.
unsafe impl Send for Text {}
// SAFETY: as above.
unsafe impl Sync for Text {}

/// The block of a text of `len` bytes, which start right after the head (a `u8` needs no padding).
fn layout(len: usize) -> Layout {
    Layout::array::<u8>(len).and_then(|text| Layout::new::<Head>().extend(text)).expect("a text shorter than isize::MAX").0
}

impl Text {
    pub fn as_str(&self) -> &str {
        self
    }

    fn head(&self) -> &Head {
        // SAFETY: the head is there and initialised for as long as `self` holds its count.
        unsafe { self.0.as_ref() }
    }
}

impl std::ops::Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        // SAFETY: `len` bytes of UTF-8 follow the head (none after `EMPTY`), unchanged for as long as `self` holds its count. The
        // pointer is the block's own, not one made from `&Head`, so it may read past the head.
        unsafe { std::str::from_utf8_unchecked(std::slice::from_raw_parts(self.0.add(1).cast::<u8>().as_ptr(), self.head().len)) }
    }
}

impl Clone for Text {
    fn clone(&self) -> Self {
        // As `Arc`: `self` keeps the text there, so nothing needs ordering; leaked clones must not bring the count round to 0.
        if !std::ptr::eq(self.0.as_ptr(), &EMPTY) && self.head().count.fetch_add(1, Ordering::Relaxed) > isize::MAX as usize {
            std::process::abort();
        }
        Self(self.0)
    }
}

impl Drop for Text {
    fn drop(&mut self) {
        // As `Arc`: every other holder's reads (`Release`) are over before (`Acquire`) the last one frees the block.
        if !std::ptr::eq(self.0.as_ptr(), &EMPTY) && self.head().count.fetch_sub(1, Ordering::Release) == 1 {
            // The final decrement belongs to the other holders' release sequences.
            // Like Arc under ThreadSanitizer, acquire through the count itself so the
            // synchronization is visible to tools that cannot model standalone fences.
            self.head().count.load(Ordering::Acquire);
            // SAFETY: this was the last holder of a heap block made by `From<&str>` with the same layout.
            unsafe { dealloc(self.0.as_ptr().cast(), layout(self.head().len)) }
        }
    }
}

impl From<&str> for Text {
    fn from(s: &str) -> Self {
        if s.is_empty() { return Self::default(); } // allocates nothing
        let block = layout(s.len());
        // SAFETY: the layout is not empty (it has the head). The new block is aligned for a head and has room for it and the bytes
        // of `s` after it, and nothing else knows it.
        unsafe {
            let Some(head) = NonNull::new(alloc(block).cast::<Head>()) else { handle_alloc_error(block) };
            head.write(Head { count: AtomicUsize::new(1), len: s.len() });
            head.add(1).cast::<u8>().copy_from_nonoverlapping(NonNull::from(s).cast(), s.len());
            Self(head)
        }
    }
}

impl Default for Text {
    fn default() -> Self {
        Self(NonNull::from(&EMPTY))
    }
}

impl Eq for Text {}
impl PartialEq for Text {
    fn eq(&self, other: &Self) -> bool { self.0 == other.0 || **self == **other }
}

impl PartialOrd for Text {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(other)) }
}
impl Ord for Text {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering { (**self).cmp(other) }
}
impl std::hash::Hash for Text {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) { (**self).hash(state) }
}

impl std::fmt::Debug for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl std::fmt::Display for Text {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl From<&String> for Text {
    fn from(s: &String) -> Self {
        s.as_str().into()
    }
}

impl From<String> for Text {
    fn from(s: String) -> Self {
        s.as_str().into()
    }
}

impl PartialEq<str> for Text {
    fn eq(&self, other: &str) -> bool {
        **self == *other
    }
}

impl PartialEq<&str> for Text {
    fn eq(&self, other: &&str) -> bool {
        **self == **other
    }
}

impl From<Text> for String {
    fn from(s: Text) -> Self {
        (*s).into()
    }
}

#[cfg(test)]
#[path = "../tests/it/text_tests.rs"]
mod tests;
