//! What the panel looks up of the only selected commit once its details are there (G13, docs/decisions/0197): the
//! branches and the tags that have it, what its signature is worth, and the issues of Jira that its message names (G55,
//! docs/decisions/0200). The answers of another commit are dropped with what waited for them.

use std::sync::Arc;

use webcyclone_plugin_api::BoxFuture;

use super::super::alarm::Alarm;
use crate::{
    jira::Card,
    log::{
        Details, LogSource, ObjectId,
        about::{Containing, Signature},
    },
};

/// Something that is asked, and what is known of it meanwhile.
struct Answer<T> {
    asked: Option<BoxFuture<'static, Option<T>>>,
    known: Option<T>,
}

impl<T> Default for Answer<T> {
    fn default() -> Self {
        Self {
            asked: None,
            known: None,
        }
    }
}

impl<T> Answer<T> {
    fn look(&mut self, alarm: &Arc<Alarm>) -> bool {
        let Some(asked) = &mut self.asked else {
            return false;
        };
        let Some(answer) = alarm.look(asked.as_mut()) else {
            return false;
        };
        self.asked = None;
        self.known = answer;
        true
    }
}

#[derive(Default)]
pub(super) struct About {
    commit: Option<ObjectId>,
    containing: Answer<Containing>,
    signature: Answer<Signature>,
    cards: Answer<Vec<Card>>,
    /// The person asked for all the names.
    pub(super) has_all_names: bool,
}

impl About {
    pub(super) fn containing(&self) -> Option<&Containing> {
        self.containing.known.as_ref()
    }

    pub(super) fn signature(&self) -> Option<&Signature> {
        self.signature.known.as_ref()
    }

    pub(super) fn cards(&self) -> &[Card] {
        self.cards.known.as_deref().unwrap_or_default()
    }

    /// The panel has these commits now: the only one is looked up.
    pub(super) fn show(&mut self, commits: &[Details], source: &dyn LogSource) {
        *self = Self::default();
        let [details] = commits else {
            return;
        };
        self.commit = Some(details.id);
        self.containing.asked = Some(source.containing(details.id));
        if details.is_signed {
            self.signature.asked = Some(source.signature(details.id));
        }
        self.cards.asked = Some(source.cards(&details.message));
    }

    /// The references changed: what is known stays until the new answer is there.
    pub(super) fn ask_again(&mut self, source: &dyn LogSource) {
        if let Some(commit) = self.commit {
            self.containing.asked = Some(source.containing(commit));
        }
    }

    pub(super) fn look(&mut self, alarm: &Arc<Alarm>) -> bool {
        let containing = self.containing.look(alarm);
        let signature = self.signature.look(alarm);
        self.cards.look(alarm) || signature || containing
    }
}
