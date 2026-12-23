//! Text that several places keep: a clone shares it.
use std::sync::Arc;

/// Text that never changes once made. A big library's titles, tags, names and hashes are held by the library and by song select:
/// a clone is a count, not a copy.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Text(Arc<str>);

impl Text {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::ops::Deref for Text {
    type Target = str;
    fn deref(&self) -> &str {
        &self.0
    }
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

impl From<&str> for Text {
    fn from(s: &str) -> Self {
        // An empty one allocates nothing.
        if s.is_empty() { Self::default() } else { Self(s.into()) }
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
