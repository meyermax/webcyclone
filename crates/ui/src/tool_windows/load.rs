//! Content of a tool window that a plugin gives: a level of a tree, a list, a text.

use super::text::SharedString;

/// Content that is asked for when it has to be shown and asked for again when it changes. There is one
/// request at a time.
#[derive(Debug)]
pub(super) struct Load<T> {
    content: Option<Result<T, SharedString>>,
    is_asked: bool,
    /// The content changed after it was asked for the last time.
    is_stale: bool,
}

impl<T> Default for Load<T> {
    fn default() -> Self {
        Self {
            content: None,
            is_asked: false,
            is_stale: false,
        }
    }
}

impl<T> Load<T> {
    /// The content or the text that says why there is none; `None` while the first answer is awaited.
    pub(super) fn content(&self) -> Option<Result<&T, &SharedString>> {
        self.content.as_ref().map(Result::as_ref)
    }

    pub(super) fn ready(&self) -> Option<&T> {
        self.content.as_ref()?.as_ref().ok()
    }

    pub(super) fn ready_mut(&mut self) -> Option<&mut T> {
        self.content.as_mut()?.as_mut().ok()
    }

    /// There is nothing to show yet and nobody has asked for it.
    pub(super) fn is_missing(&self) -> bool {
        self.content.is_none() && !self.is_asked
    }

    /// What is shown is out of date and nobody has asked again.
    pub(super) fn is_outdated(&self) -> bool {
        self.is_stale && !self.is_asked
    }

    /// What is shown is what the plugin said last, and it did not say that it changed.
    pub(super) fn is_fresh(&self) -> bool {
        self.content.is_some() && !self.is_asked && !self.is_stale
    }

    pub(super) fn is_stale(&self) -> bool {
        self.is_stale
    }

    /// The content changed. What is shown stays until the answer comes.
    pub(super) fn refresh(&mut self) {
        self.is_stale = true;
        self.retry();
    }

    /// Forgets an error, so the content is asked for again.
    pub(super) fn retry(&mut self) {
        if let Some(Err(_)) = self.content {
            self.content = None;
        }
    }

    /// The plugin was asked.
    pub(super) fn ask(&mut self) {
        self.is_asked = true;
        self.is_stale = false;
    }

    /// The plugin answered. Returns what was shown before.
    pub(super) fn answer(&mut self, content: Result<T, SharedString>) -> Option<T> {
        self.is_asked = false;
        self.content.replace(content)?.ok()
    }

    pub(super) fn take(&mut self) -> Option<T> {
        self.content.take()?.ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ru4_pl9_content_is_asked_for_once_and_again_after_a_refresh() {
        let mut load = Load::default();
        assert!(load.is_missing());

        load.ask();
        assert!(!load.is_missing());
        assert_eq!(load.answer(Ok(1)), None);
        assert!(load.is_fresh());

        load.refresh();
        assert_eq!(load.ready(), Some(&1), "stays until the answer comes");
        assert!(load.is_outdated() && !load.is_fresh());
        load.ask();
        assert!(!load.is_outdated() && !load.is_fresh());
        assert_eq!(load.answer(Ok(2)), Some(1));
        assert_eq!(load.ready(), Some(&2));
        assert!(load.is_fresh());
    }

    /// The answer may have been prepared before the change.
    #[test]
    fn ru4_pl9_a_refresh_during_a_request_asks_once_more() {
        let mut load = Load::default();
        load.ask();
        load.refresh();
        load.refresh();
        assert!(!load.is_outdated(), "one request at a time");
        load.answer(Ok(1));
        assert!(load.is_outdated());
        load.ask();
        load.answer(Ok(2));
        assert!(load.is_fresh());
    }

    #[test]
    fn ru4_rel1_an_error_is_shown_until_the_content_is_asked_for_again() {
        let mut load = Load::<u8>::default();
        load.ask();
        load.answer(Err("broken".into()));
        assert_eq!(load.content(), Some(Err(&"broken".into())));
        assert!(!load.is_missing(), "an error is not asked for by itself");
        load.retry();
        assert!(load.is_missing());

        load.ask();
        load.answer(Err("broken again".into()));
        load.refresh();
        assert_eq!(load.content(), None);
        load.ask();
        load.answer(Ok(1));
        load.retry();
        assert_eq!(load.ready(), Some(&1), "only an error is forgotten");
    }
}
