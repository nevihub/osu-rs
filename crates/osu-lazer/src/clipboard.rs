//! The clipboard the text boxes copy to and paste from.
//!
//! framework: osu.Framework/Platform/Clipboard.cs (`GetText` / `SetText`), used by `TextBox.OnPressed` for `PlatformAction.Cut`, `Copy` and
//! `Paste`.
//!
//! osu-lazer is headless and knows no operating system: the program installs its own with `set_clipboard` (one line in `osu-app`, which has
//! the window). Until then, and in every test, a clipboard that lives in memory (the oracle's headless host has the same) is used.

use std::cell::RefCell;
use std::rc::Rc;

/// What the text boxes need from the system clipboard.
pub trait Clipboard {
    /// framework: `Clipboard.GetText`; `None` when it holds no text.
    fn get_text(&self) -> Option<String>;
    /// framework: `Clipboard.SetText`
    fn set_text(&self, text: &str);
}

/// A clipboard in memory: the default, and what a headless run (a test, the oracle) has.
#[derive(Default)]
pub struct MemoryClipboard {
    text: RefCell<Option<String>>,
}

impl Clipboard for MemoryClipboard {
    fn get_text(&self) -> Option<String> {
        self.text.borrow().clone()
    }

    fn set_text(&self, text: &str) {
        *self.text.borrow_mut() = Some(text.to_string());
    }
}

thread_local! {
    static CURRENT: RefCell<Rc<dyn Clipboard>> = RefCell::new(Rc::new(MemoryClipboard::default()));
}

/// Installs the system clipboard (the thread of the window; the UI is single-threaded).
pub fn set_clipboard(c: Rc<dyn Clipboard>) {
    CURRENT.with(|cur| *cur.borrow_mut() = c);
}

/// `clipboard.GetText()`
pub fn clipboard_text() -> Option<String> {
    CURRENT.with(|cur| cur.borrow().get_text())
}

/// `clipboard.SetText(text)`
pub fn set_clipboard_text(text: &str) {
    CURRENT.with(|cur| cur.borrow().set_text(text));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_clipboard_round_trips() {
        set_clipboard(Rc::new(MemoryClipboard::default()));
        assert_eq!(clipboard_text(), None);
        set_clipboard_text("abc");
        assert_eq!(clipboard_text().as_deref(), Some("abc"));
    }
}
