//! Text built on the stack, for the numbers the screens draw every frame (`format!` would allocate each time).

use std::fmt;

/// A text of at most `N` bytes in place. Writing more than fits cuts the text at a character boundary (and `write!`
/// reports an error), so a long map title can never make a frame allocate or panic.
#[derive(Clone)]
pub struct TextBuf<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> TextBuf<N> {
    pub const fn new() -> Self {
        TextBuf { bytes: [0; N], len: 0 }
    }

    pub fn as_str(&self) -> &str {
        // Only whole characters are ever copied in, so this holds; the fallback is the empty text.
        std::str::from_utf8(&self.bytes[..self.len]).unwrap_or("")
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<const N: usize> Default for TextBuf<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> fmt::Write for TextBuf<N> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        let room = N - self.len;
        let mut take = s.len().min(room);
        while !s.is_char_boundary(take) {
            take -= 1;
        }
        self.bytes[self.len..self.len + take].copy_from_slice(&s.as_bytes()[..take]);
        self.len += take;
        if take < s.len() { Err(fmt::Error) } else { Ok(()) }
    }
}

impl<const N: usize> fmt::Display for TextBuf<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Somewhere text can be written and wiped: a `String` or a [`TextBuf`].
pub trait Sink: fmt::Write {
    fn clear(&mut self);
}

impl Sink for String {
    fn clear(&mut self) {
        String::clear(self);
    }
}

impl<const N: usize> Sink for TextBuf<N> {
    fn clear(&mut self) {
        self.len = 0;
    }
}

/// `#` for each character of a counter, as many as the longest counter text needs.
pub const WIRE: &str = "####################################";

/// The wireframe text for a counter of `n` characters.
pub fn wire(n: usize) -> &'static str {
    &WIRE[..n.min(WIRE.len())]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt::Write;

    #[test]
    fn writes_and_cuts_at_a_character_boundary() {
        let mut b = TextBuf::<8>::new();
        write!(b, "{:.2}%", 99.5).unwrap();
        assert_eq!(b.as_str(), "99.50%");
        Sink::clear(&mut b);
        assert!(write!(b, "abcdefg\u{e9}").is_err());
        assert_eq!(b.as_str(), "abcdefg");
    }
}
