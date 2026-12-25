//! The links in the texts of the log (G13, docs/decisions/0197): the number of a task and an address open in the
//! browser, the hash of a commit selects it in the log, and "Show all" shows the rest of the names.

use std::{ops::Range, rc::Rc};

use rune::{El, Link, LinkHandler, LinkPaint, Span};
use webcyclone_plugin_api::themes::ColorRole;
use webcyclone_view_api::Look;

use super::{Log, panel::SHOW_ALL};
use crate::log::{Details, issues::Issues};

/// Stands before the hash in the id of a link to a commit: no address of the web begins so.
const COMMIT: &str = "commit:";

/// The id of a link to a commit, by its full hash.
pub fn commit_link(id: &str) -> String {
    format!("{COMMIT}{id}")
}

/// The links of the message of a commit from its start. A hash in an address is a part of the address.
pub(super) fn of_message(details: &Details, issues: &Issues) -> Vec<(Range<usize>, String)> {
    let mut links = issues.links(&details.message);
    for (range, id) in &details.hashes {
        let is_free = links
            .iter()
            .all(|(taken, _)| range.end <= taken.start || taken.end <= range.start);
        if is_free {
            links.push((range.clone(), commit_link(&id.to_string())));
        }
    }
    links.sort_by_key(|(range, _)| range.start);
    links
}

/// The words with their links, which are pressed in them.
pub(super) fn linked(
    words: El,
    links: Vec<(Range<usize>, String)>,
    log: &Rc<Log>,
    look: &Look,
) -> El {
    if links.is_empty() {
        return words;
    }
    let color = look.color(ColorRole::Link);
    let spans = links.iter();
    let spans = spans.map(|(range, _)| Span::new(range.start, range.end).color(color));
    let words = words.spans(spans.collect::<Vec<_>>());
    let words = links.into_iter().fold(words, |words, (range, id)| {
        let link = Link::new(range, id).hover(LinkPaint::new().underline(color));
        words.link(link)
    });
    let log = log.clone();
    words.on_link_handler(LinkHandler::any(move |id, _tx| log.follow(id)))
}

impl Log {
    pub(super) fn follow(&self, id: &str) {
        match id.strip_prefix(COMMIT) {
            Some(id) => self.source.show_commit(id.to_owned()),
            None if id == SHOW_ALL => self.model.borrow_mut().show_all_names(),
            None => self.model.borrow_mut().open_url(id),
        }
    }
}
