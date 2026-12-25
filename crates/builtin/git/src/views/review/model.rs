//! What the window Merge Requests knows, without the screen (G27, docs/decisions/0200): where the reviews are, the list as
//! far as it was read, the selected row, the login.

use std::sync::Arc;

use webcyclone_plugin_api::{BoxFuture, hosting::Kind};

use super::super::alarm::Alarm;
use crate::review::{
    Place, Project, ReviewSource, Selected,
    model::{Page, Review},
    server::Trouble,
};

type Waits<T> = Option<BoxFuture<'static, T>>;

/// What the window shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Screen {
    /// The repository is looked at.
    Looking,
    NoRepository,
    NoHosting,
    Another(String),
    Failed(String),
    /// The fields of a login to a server; `can_leave`: there is a list to go back to.
    Login {
        kind: Kind,
        address: String,
        can_leave: bool,
    },
    List,
}

#[derive(Default)]
pub(super) struct Model {
    /// `None` until the remote is read.
    place: Option<Result<Place, String>>,
    placing: Waits<Result<Place, String>>,
    /// The person wants another account.
    is_adding: bool,
    entering: Waits<Result<(), Trouble>>,
    /// Why the last login did not end well.
    pub(super) refusal: Option<Trouble>,

    pub(super) reviews: Vec<Review>,
    next: Option<u32>,
    /// The page that is read, and whether it goes after the ones there are.
    listing: Option<(bool, BoxFuture<'static, Result<Page, Trouble>>)>,
    /// The list was read at least once.
    pub(super) is_read: bool,
    /// Why the last page did not come.
    pub(super) trouble: Option<Trouble>,
    selected: Option<u64>,
    /// Grows with what the rows show.
    pub(super) version: u64,
}

impl Model {
    pub(super) fn screen(&self) -> Screen {
        let place = match &self.place {
            None => return Screen::Looking,
            Some(Err(reason)) => return Screen::Failed(reason.clone()),
            Some(Ok(place)) => place,
        };
        match place {
            Place::NoRepository => Screen::NoRepository,
            Place::NoHosting => Screen::NoHosting,
            Place::Another(host) => Screen::Another(host.clone()),
            Place::LoggedOut { kind, address } => Screen::Login {
                kind: *kind,
                address: address.clone(),
                can_leave: false,
            },
            Place::LoggedIn(Project { account, .. }) => {
                let is_refused = self.trouble == Some(Trouble::WrongToken);
                match self.is_adding || is_refused {
                    true => Screen::Login {
                        kind: account.kind,
                        address: account.address.clone(),
                        can_leave: !is_refused,
                    },
                    false => Screen::List,
                }
            }
        }
    }

    pub(super) fn project(&self) -> Option<&Project> {
        match self.place.as_ref()?.as_ref().ok()? {
            Place::LoggedIn(project) => Some(project),
            _ => None,
        }
    }

    /// Looks again where the reviews are; what is shown stays until that is known.
    pub(super) fn find_the_place(&mut self, source: &dyn ReviewSource) {
        self.placing = Some(source.place());
    }

    pub(super) fn wants_an_account(&mut self) {
        self.is_adding = true;
        self.refusal = None;
    }

    pub(super) fn leave_the_login(&mut self) {
        self.is_adding = false;
        self.refusal = None;
    }

    pub(super) fn is_entering(&self) -> bool {
        self.entering.is_some()
    }

    pub(super) fn log_in(&mut self, entering: BoxFuture<'static, Result<(), Trouble>>) {
        self.refusal = None;
        self.entering = Some(entering);
    }

    /// Reads the list from its start.
    pub(super) fn read(&mut self, source: &dyn ReviewSource) {
        let filter = source.state().filter();
        self.listing = self
            .project()
            .map(|project| (false, source.reviews(project, &filter, 1)));
    }

    /// Reads the next page, unless one is read already or there is none.
    pub(super) fn read_more(&mut self, source: &dyn ReviewSource) {
        if !self.may_read_more() {
            return;
        }
        let filter = source.state().filter();
        let page = self.next.unwrap_or(1);
        self.listing = self
            .project()
            .map(|project| (true, source.reviews(project, &filter, page)));
    }

    pub(super) fn may_read_more(&self) -> bool {
        self.next.is_some() && self.listing.is_none() && self.trouble.is_none()
    }

    pub(super) fn has_more(&self) -> bool {
        self.next.is_some()
    }

    pub(super) fn is_reading(&self) -> bool {
        self.listing.is_some()
    }

    /// Takes what came. `true`: the list begins anew.
    pub(super) fn look(&mut self, source: &dyn ReviewSource, alarm: &Arc<Alarm>) -> bool {
        if let Some(entering) = &mut self.entering
            && let Some(entered) = alarm.look(entering.as_mut())
        {
            self.entering = None;
            match entered {
                Ok(()) => {
                    self.is_adding = false;
                    self.trouble = None;
                    // The same project with the same account is read again too: its token is another one.
                    self.place = None;
                    self.find_the_place(source);
                }
                Err(refusal) => self.refusal = Some(refusal),
            }
        }
        if let Some(placing) = &mut self.placing
            && let Some(place) = alarm.look(placing.as_mut())
        {
            self.placing = None;
            if self.place.as_ref() != Some(&place) {
                self.place = Some(place);
                self.forget_the_list();
                self.read(source);
            }
        }
        let mut is_new = false;
        if let Some((is_more, listing)) = &mut self.listing
            && let Some(page) = alarm.look(listing.as_mut())
        {
            let is_more = *is_more;
            self.listing = None;
            is_new = !is_more;
            self.take(page, is_more);
        }
        is_new
    }

    fn take(&mut self, page: Result<Page, Trouble>, is_more: bool) {
        self.version += 1;
        self.is_read = true;
        let page = match page {
            Ok(page) => page,
            Err(trouble) => return self.trouble = Some(trouble),
        };
        self.trouble = None;
        self.next = page.next;
        if !is_more {
            self.reviews = page.reviews;
            return;
        }
        // Between two pages a review may have moved from one to the other.
        let known: Vec<u64> = self.reviews.iter().map(|review| review.number).collect();
        let new = page.reviews.into_iter();
        self.reviews
            .extend(new.filter(|review| !known.contains(&review.number)));
    }

    fn forget_the_list(&mut self) {
        self.reviews.clear();
        (self.next, self.listing) = (None, None);
        (self.is_read, self.trouble) = (false, None);
        self.version += 1;
    }

    /// The person opened a review: it is not new any more.
    pub(super) fn opened(&mut self, number: u64) {
        let mut reviews = self.reviews.iter_mut();
        if let Some(review) = reviews.find(|review| review.number == number) {
            review.is_new = false;
            self.version += 1;
        }
    }

    // The selection.

    /// The selected row; the first one while the selected review is not in the list.
    pub(super) fn row(&self) -> usize {
        let mut reviews = self.reviews.iter();
        let row = reviews.position(|review| Some(review.number) == self.selected);
        row.unwrap_or(0)
    }

    pub(super) fn select(&mut self, row: usize) {
        let row = row.min(self.reviews.len().saturating_sub(1));
        self.selected = self.reviews.get(row).map(|review| review.number);
        self.version += 1;
    }

    /// What the commands of the window are about.
    pub(super) fn selected(&self) -> Option<Selected> {
        let review = self.reviews.get(self.row())?;
        Some(Selected {
            project: self.project()?.clone(),
            number: review.number,
            updated: review.updated,
            address: review.address.clone(),
        })
    }
}
