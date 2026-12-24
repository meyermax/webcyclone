//! The text the tool windows keep: an id, a label, a title. Cheap to clone and to send between threads, as the shared
//! strings of the window of `main` were; a level of a tree is prepared off the main thread (AR-4).

use std::{borrow::Borrow, fmt, ops::Deref, sync::Arc};

#[derive(Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct SharedString(Arc<str>);

impl SharedString {
    pub(crate) fn new(text: &str) -> Self {
        Self(Arc::from(text))
    }
}

impl Deref for SharedString {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl Borrow<str> for SharedString {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for SharedString {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl From<String> for SharedString {
    fn from(text: String) -> Self {
        Self(Arc::from(text))
    }
}

impl From<&str> for SharedString {
    fn from(text: &str) -> Self {
        Self::new(text)
    }
}

impl From<SharedString> for String {
    fn from(text: SharedString) -> Self {
        text.0.as_ref().to_owned()
    }
}

impl From<std::borrow::Cow<'_, str>> for SharedString {
    fn from(text: std::borrow::Cow<'_, str>) -> Self {
        Self(Arc::from(text.as_ref()))
    }
}

impl fmt::Display for SharedString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&*self.0, f)
    }
}

impl fmt::Debug for SharedString {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&*self.0, f)
    }
}

impl PartialEq<str> for SharedString {
    fn eq(&self, other: &str) -> bool {
        &*self.0 == other
    }
}

impl PartialEq<&str> for SharedString {
    fn eq(&self, other: &&str) -> bool {
        &*self.0 == *other
    }
}
