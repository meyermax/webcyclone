//! What the page of a merge request knows, without the screen (G28, docs/decisions/0200): what the server says of it, the
//! files as a tree with what the person has viewed, the conversation, what is asked of the server now.

use std::{collections::HashSet, sync::Arc};

use webcyclone_plugin_api::{BoxFuture, hosting::Kind};

use super::{
    super::super::{
        alarm::Alarm,
        log::tree::{TreeRow, tree_of, visible_rows},
    },
    FILES, TIMELINE,
    talk::{Mention, Shows, What, Writing, id_of},
};
use crate::{
    jira::Card,
    review::{
        Offered, Place, Project, ReviewSource, Selected,
        detail::{
            Act, Detail, Entry, Merge, Note, NoteId, Obstacle, Progress, ReviewCommit, ReviewFile,
            Revisions, Say, Verdict,
        },
        lines::Talk,
        model::{Person, Stage, prefix},
        server::Trouble,
    },
};

/// The pauses before the server is asked again: while it rebases or looks whether the review can be merged, and while
/// the checks run.
const SOON: f64 = 2.;
const LATER: f64 = 30.;

type Waits<T> = Option<BoxFuture<'static, Result<T, Trouble>>>;

/// Something of the server: what came last, and what is on its way.
pub(in crate::views::review) struct Part<T> {
    pub(in crate::views::review) read: Option<Result<T, Trouble>>,
    /// Why the last reading brought nothing newer than what there is.
    pub(in crate::views::review) stale: Option<Trouble>,
    waits: Waits<T>,
}

impl<T> Default for Part<T> {
    fn default() -> Self {
        Self {
            read: None,
            stale: None,
            waits: None,
        }
    }
}

impl<T> Part<T> {
    /// What there is stays until the new one comes.
    pub(in crate::views::review) fn ask(&mut self, waits: BoxFuture<'static, Result<T, Trouble>>) {
        self.waits = Some(waits);
    }

    /// `true`: it came now. A trouble does not take away what was read before.
    pub(in crate::views::review) fn look(&mut self, alarm: &Arc<Alarm>) -> bool {
        let Some(waits) = &mut self.waits else {
            return false;
        };
        let Some(read) = alarm.look(waits.as_mut()) else {
            return false;
        };
        self.waits = None;
        self.stale = None;
        match read {
            Err(trouble) if matches!(self.read, Some(Ok(_))) => self.stale = Some(trouble),
            read => self.read = Some(read),
        }
        true
    }

    pub(in crate::views::review) fn get(&self) -> Option<&T> {
        self.read.as_ref()?.as_ref().ok()
    }

    pub(in crate::views::review) fn trouble(&self) -> Option<&Trouble> {
        self.read.as_ref()?.as_ref().err()
    }
}

/// The half of the page under its head.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Half {
    #[default]
    Files,
    Timeline,
}

impl Half {
    /// The element that takes the focus.
    pub(super) fn list(self) -> &'static str {
        match self {
            Self::Files => FILES,
            Self::Timeline => TIMELINE,
        }
    }
}

/// The fields of Merge… while the person fills them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Merging {
    pub(super) squash: bool,
    pub(super) removes_source: bool,
}

#[derive(Default)]
pub(super) struct Model {
    number: u64,
    place: Option<Result<Place, String>>,
    placing: Option<BoxFuture<'static, Result<Place, String>>>,
    pub(super) detail: Part<Detail>,
    pub(super) commits: Part<Vec<ReviewCommit>>,
    pub(super) files: Part<Vec<ReviewFile>>,
    pub(super) timeline: Part<Vec<Entry>>,

    pub(super) half: Half,
    /// The timeline from its beginning, not its last entries only.
    pub(super) shows_all: bool,
    /// The commit whose files are shown; `None`: the files of the whole review.
    pub(super) commit: Option<String>,
    tree: Vec<TreeRow>,
    pub(super) visible: Vec<usize>,
    collapsed: HashSet<String>,
    viewed: Vec<bool>,
    /// The selected row of the ones in sight.
    pub(super) row: usize,

    pub(super) merging: Option<Merging>,
    /// The issues that its title and its branch name (G55), and the text that they were asked for.
    pub(super) cards: Vec<Card>,
    named: String,
    carding: Option<BoxFuture<'static, Vec<Card>>>,
    acting: Option<BoxFuture<'static, Result<(), Trouble>>>,
    // The conversations (G29).
    pub(super) shows: Shows,
    pub(super) writing: Option<Writing>,
    /// What was written and is asked of the server now: the field goes with the answer, unless the person writes something
    /// else by then.
    saying: Option<String>,
    /// What is asked of the server now leaves nothing to merge as the fields of Merge… say it.
    ends_the_merging: bool,
    /// The note that goes once the person says so again.
    pub(super) deleting: Option<NoteId>,
    /// The note under which the reactions are offered.
    pub(super) reacting: Option<u64>,
    people: Part<Vec<Person>>,
    uploading: Waits<String>,
    /// The Markdown of a file that the server took, for the field.
    uploaded: Option<String>,
    /// Why the server did not do what the person asked for last.
    pub(super) refusal: Option<Trouble>,
    /// The state of the review came since the last call of [`Model::again_after`].
    has_come: bool,
    /// Grows with what the rows show.
    pub(super) version: u64,
}

impl Model {
    pub(super) fn new(number: u64) -> Self {
        Self {
            number,
            ..Self::default()
        }
    }

    pub(super) fn number(&self) -> u64 {
        self.number
    }

    /// The hosting: what the page offers differs a little.
    pub(super) fn kind(&self) -> Kind {
        let kind = self.project().map(|project| project.account.kind);
        kind.unwrap_or(Kind::GitLab)
    }

    /// What stands before the number: `!12` on GitLab, `#12` on GitHub.
    pub(super) fn prefix(&self) -> char {
        prefix(self.kind())
    }

    /// The last commit that the person saw, when they may ask for changes: GitHub has a review for it.
    pub(super) fn asks_for_changes_of(&self) -> Option<String> {
        let detail = self.detail.get()?;
        let may = detail
            .approvals
            .as_ref()
            .is_some_and(|approvals| approvals.may);
        (may && self.kind() == Kind::GitHub).then(|| detail.revisions.head.clone())
    }

    /// What is said at the lines, once the server has said all of it.
    pub(super) fn talk(&self) -> Option<Talk> {
        let revisions = &self.detail.get()?.revisions;
        let timeline = self.timeline.get()?;
        Some(Talk::of(self.project()?, self.number, revisions, timeline))
    }

    pub(super) fn project(&self) -> Option<&Project> {
        match self.place.as_ref()?.as_ref().ok()? {
            Place::LoggedIn(project) => Some(project),
            _ => None,
        }
    }

    /// The person is not logged in to the server any more, or the project has no server.
    pub(super) fn is_without_a_server(&self) -> bool {
        self.place.is_some() && self.project().is_none()
    }

    /// Whether it is the person themself.
    pub(super) fn is_me(&self, person: u64) -> bool {
        let me = self.project().map(|project| project.account.person.id);
        me == Some(person)
    }

    pub(super) fn find_the_place(&mut self, source: &dyn ReviewSource) {
        self.placing = Some(source.place());
    }

    /// Asks the server for all of it again.
    pub(super) fn read(&mut self, source: &dyn ReviewSource) {
        let Some(project) = self.project().cloned() else {
            return;
        };
        self.detail.ask(source.detail(&project, self.number));
        self.commits.ask(source.commits(&project, self.number));
        self.timeline.ask(source.timeline(&project, self.number));
        self.read_the_files(source);
    }

    fn read_the_files(&mut self, source: &dyn ReviewSource) {
        if let Some(project) = self.project().cloned() {
            let files = source.files(&project, self.number, self.commit.as_deref());
            self.files.ask(files);
        }
    }

    /// Takes what came.
    pub(super) fn look(&mut self, source: &dyn ReviewSource, alarm: &Arc<Alarm>) {
        if let Some(placing) = &mut self.placing
            && let Some(place) = alarm.look(placing.as_mut())
        {
            self.placing = None;
            if self.place.as_ref() != Some(&place) {
                self.place = Some(place);
                self.read(source);
            }
        }
        if let Some(acting) = &mut self.acting
            && let Some(acted) = alarm.look(acting.as_mut())
        {
            self.acting = None;
            // What changed is read again by the news of the source.
            let is_said = self.saying.take().is_some();
            match acted {
                Ok(()) => {
                    (self.deleting, self.reacting) = (None, None);
                    if self.ends_the_merging {
                        self.merging = None;
                    }
                    if is_said {
                        self.writing = None;
                    }
                }
                Err(trouble) => self.refusal = Some(trouble),
            }
        }
        if let Some(uploading) = &mut self.uploading
            && let Some(uploaded) = alarm.look(uploading.as_mut())
        {
            self.uploading = None;
            match uploaded {
                Ok(markdown) => self.uploaded = Some(markdown),
                Err(trouble) => self.refusal = Some(trouble),
            }
        }
        self.people.look(alarm);
        if self.detail.look(alarm) {
            // The person has opened it as it is now.
            if let Some((detail, project)) = self.detail.get().zip(self.project()) {
                source.has_opened(project, self.number, detail.review.updated);
            }
            self.has_come = true;
            let names =
                |detail: &Detail| format!("{} {}", detail.review.title, detail.review.source);
            let named = self.detail.get().map(names).unwrap_or_default();
            if self.named != named {
                self.carding = Some(source.cards(&named));
                self.named = named;
            }
        }
        if let Some(carding) = &mut self.carding
            && let Some(cards) = alarm.look(carding.as_mut())
        {
            (self.cards, self.carding) = (cards, None);
        }
        self.commits.look(alarm);
        self.timeline.look(alarm);
        if self.files.look(alarm) {
            self.show_the_files(source);
        }
        self.version += 1;
    }

    /// When the state of the review has to be asked for again, in seconds from now, once it came: the server is still at
    /// something that the person waits for.
    pub(super) fn again_after(&mut self) -> Option<f64> {
        let detail = std::mem::take(&mut self.has_come).then(|| self.detail.get())??;
        let pipeline = detail.pipeline.as_ref().map(|pipeline| pipeline.progress);
        match pipeline {
            _ if detail.review.stage != Stage::Open => None,
            _ if detail.is_rebasing || detail.obstacles.contains(&Obstacle::Checking) => Some(SOON),
            Some(Progress::Waiting | Progress::Running) => Some(LATER),
            _ => None,
        }
    }

    /// Asks for the state of the review only.
    pub(super) fn read_the_state(&mut self, source: &dyn ReviewSource) {
        if let Some(project) = self.project().cloned() {
            self.detail.ask(source.detail(&project, self.number));
        }
    }

    /// The review as the commands of the plugin take it.
    pub(super) fn selected(&self) -> Option<Selected> {
        Some(Selected::new(self.project()?, &self.detail.get()?.review))
    }

    pub(super) fn offered(&self) -> Offered {
        let reviewers = self.detail.get().map(|detail| &detail.reviewers);
        let reviewers = reviewers.into_iter().flatten();
        Offered {
            commits: self.commits.get().cloned().unwrap_or_default(),
            reviewers: reviewers.map(|one| one.person.clone()).collect(),
            ..Offered::default()
        }
    }

    // What the person does.

    pub(super) fn is_acting(&self) -> bool {
        self.acting.is_some()
    }

    /// Asks the server to do something; one thing after another.
    pub(super) fn act(&mut self, source: &dyn ReviewSource, act: Act) {
        if self.is_acting() {
            return;
        }
        if let Some(project) = self.project().cloned() {
            self.refusal = None;
            // A comment or a reaction does not take the message that is written for the merge.
            self.ends_the_merging =
                matches!(act, Act::Merge(_) | Act::Close | Act::Reopen | Act::Rebase);
            self.acting = Some(source.act(&project, self.number, act));
        }
    }

    // The conversations.

    pub(super) fn say(&mut self, source: &dyn ReviewSource, say: Say) {
        self.act(source, Act::Say(say));
    }

    /// The field for a note. The answer to what was said before does not take it away.
    pub(super) fn write(&mut self, what: What) {
        self.writing = Some(Writing::new(what));
        self.saying = None;
    }

    /// Says what is in the field.
    pub(super) fn say_what_is_written(
        &mut self,
        source: &dyn ReviewSource,
        text: &str,
        is_draft: bool,
    ) {
        let say = self
            .writing
            .as_ref()
            .and_then(|own| own.say(text, is_draft));
        if let Some(say) = say.filter(|_| !self.is_acting()) {
            self.say(source, say);
            self.saying = self.is_acting().then(|| text.to_owned());
        }
    }

    /// The caret or the text of the field is another: the people whom `@` offers may be too.
    pub(super) fn typed(&mut self, source: &dyn ReviewSource, text: &str, caret: usize) {
        let mention = Mention::at(text, caret);
        let wants_people = mention.is_some() && self.people.read.is_none();
        self.saying = self.saying.take().filter(|said| said == text);
        if let Some(writing) = &mut self.writing {
            writing.mention = mention;
        }
        if wants_people
            && self.people.waits.is_none()
            && let Some(project) = self.project().cloned()
        {
            self.people.ask(source.people(&project));
        }
    }

    pub(super) fn offered_people(&self) -> Vec<&Person> {
        let mention = self.writing.as_ref().and_then(|own| own.mention.as_ref());
        match (mention, self.people.get()) {
            (Some(mention), Some(people)) => mention.offers(people),
            _ => Vec::new(),
        }
    }

    /// The next one of the offered people, or the one before.
    pub(super) fn pick(&mut self, forward: bool) {
        let count = self.offered_people().len();
        let mention = self.writing.as_mut().and_then(|own| own.mention.as_mut());
        if let Some(mention) = mention.filter(|_| count > 0) {
            let step = if forward { 1 } else { count - 1 };
            mention.picked = (mention.picked + step) % count;
        }
    }

    /// Where the name goes into the text and what goes there.
    pub(super) fn take_the_mention(&mut self) -> Option<(usize, usize, String)> {
        let mention = self.writing.as_ref()?.mention.clone()?;
        let offered = self.offered_people();
        let login = format!("@{} ", offered.get(mention.picked)?.login);
        self.writing.as_mut()?.mention = None;
        Some((mention.from, mention.to, login))
    }

    /// Sends a file to the server; its Markdown goes into the field.
    pub(super) fn upload(&mut self, source: &dyn ReviewSource, file: &str) {
        if let Some(project) = self.project().filter(|_| self.writing.is_some()) {
            self.uploading = Some(source.upload(project, file));
            self.refusal = None;
        }
    }

    /// The text of the note that is edited.
    pub(super) fn text_to_edit(&self) -> Option<String> {
        let What::Edit(wanted) = &self.writing.as_ref()?.what else {
            return None;
        };
        let entries = self.timeline.get()?.iter();
        let mut conversations = entries.filter_map(|entry| match entry {
            Entry::Conversation(conversation) => Some(conversation),
            _ => None,
        });
        conversations.find_map(|one| {
            let mut notes = one.notes.iter();
            let note = notes.find(|note| id_of(one, note) == *wanted)?;
            Some(note.body.clone())
        })
    }

    pub(super) fn is_uploading(&self) -> bool {
        self.uploading.is_some()
    }

    pub(super) fn take_the_upload(&mut self) -> Option<String> {
        self.uploaded.take()
    }

    /// How many drafts nobody but the person sees.
    pub(super) fn drafts(&self) -> usize {
        let entries = self.timeline.get().into_iter().flatten();
        let notes = entries.filter_map(|entry| match entry {
            Entry::Conversation(conversation) => Some(&conversation.notes),
            _ => None,
        });
        notes.flatten().filter(|note| note.is_draft).count()
    }

    /// The reaction of the person comes, or goes when it is there.
    pub(super) fn react(&self, conversation: &str, note: &Note, name: &str) -> Option<Say> {
        let me = self.project()?.account.person.id;
        let own = note.reactions.iter().find(|one| one.name == name);
        let is_there = own.is_some_and(|one| one.by.iter().any(|by| by.id == me));
        Some(Say::React {
            conversation: conversation.to_owned(),
            note: note.id,
            name: name.to_owned(),
            me,
            is_there: !is_there,
        })
    }

    /// Opens the difference of the file that a conversation is about.
    pub(super) fn open_the_file(&mut self, source: &dyn ReviewSource, path: &str) {
        let files = self.all_files().iter();
        let file = files
            .map(|file| file.changed.path.as_str())
            .position(|own| own == path);
        let row = self.visible.iter().position(|at| {
            let row = self.tree.get(*at).and_then(|row| row.file);
            row.is_some() && row == file
        });
        if let Some(row) = row {
            self.row = row;
            self.open_diff(source);
        }
    }

    fn stage(&self) -> Option<Stage> {
        self.detail.get().map(|detail| detail.review.stage)
    }

    /// Approve, or take the approval back; `None`: the person may do neither.
    pub(super) fn approval(&self) -> Option<Act> {
        let detail = self.detail.get()?;
        if detail.review.stage != Stage::Open {
            return None;
        }
        let approvals = detail.approvals.as_ref()?;
        match (approvals.is_mine, approvals.may) {
            (true, _) => approvals.may_take_back.then_some(Act::TakeApprovalBack),
            (false, true) => Some(Act::Approve {
                head: detail.revisions.head.clone(),
            }),
            (false, false) => None,
        }
    }

    pub(super) fn is_open(&self) -> bool {
        self.stage() == Some(Stage::Open)
    }

    pub(super) fn may_merge(&self) -> bool {
        self.detail.get().is_some_and(|detail| detail.can_merge)
    }

    /// The fields of Merge… with what the author asked for.
    pub(super) fn begin_to_merge(&mut self) {
        if let Some(detail) = self.detail.get().filter(|detail| detail.can_merge) {
            self.merging = Some(Merging {
                squash: detail.squash,
                removes_source: detail.removes_source,
            });
            self.refusal = None;
        }
    }

    /// The merge as the fields say it; `message`: the text of the field, an empty one leaves it to the server.
    pub(super) fn merge(&self, message: &str) -> Option<Act> {
        let (merging, detail) = (self.merging?, self.detail.get()?);
        let message = message.trim();
        Some(Act::Merge(Merge {
            head: detail.revisions.head.clone(),
            message: (!message.is_empty()).then(|| message.to_owned()),
            squash: merging.squash,
            removes_source: merging.removes_source,
        }))
    }

    /// The draft becomes ready: its title without the mark.
    pub(super) fn post(&self) -> Option<Act> {
        let review = &self.detail.get()?.review;
        (review.is_draft && review.stage == Stage::Open).then(|| Act::Post {
            title: review.title.clone(),
        })
    }

    /// A person becomes a reviewer, or is none any more.
    pub(super) fn toggle_reviewer(&self, person: Person) -> Option<Act> {
        let detail = self.detail.get()?;
        // On GitHub who has reviewed is not asked any more: to name them would ask them again.
        let is_asked = |verdict| self.kind() != Kind::GitHub || verdict == Verdict::Waits;
        let people = detail.reviewers.iter().filter(|one| is_asked(one.verdict));
        let mut people: Vec<Person> = people.map(|one| one.person.clone()).collect();
        let before = people.len();
        people.retain(|one| one.id != person.id);
        if people.len() == before {
            people.push(person);
        }
        (detail.review.stage == Stage::Open).then_some(Act::Reviewers(people))
    }

    /// The person becomes a reviewer; `None`: they are one, or it is their own review.
    pub(super) fn review_myself(&self) -> Option<Act> {
        let (me, detail) = (&self.project()?.account.person, self.detail.get()?);
        // GitHub asks nobody to review by themselves: who may, reviews.
        if self.kind() == Kind::GitHub {
            return None;
        }
        let is_there = detail.reviewers.iter().any(|one| one.person.id == me.id);
        match is_there || detail.review.author.id == me.id {
            true => None,
            false => self.toggle_reviewer(me.clone()),
        }
    }

    /// Asks a reviewer who said something to look again.
    pub(super) fn ask_again(&self, person: u64) -> Option<Act> {
        let detail = self.detail.get()?;
        let mut said = detail.reviewers.iter();
        let one = said.find(|one| one.person.id == person && one.verdict != Verdict::Waits)?;
        let person = one.person.clone();
        (detail.review.stage == Stage::Open).then_some(Act::AskAgain(person))
    }

    /// Close an open one, open a closed one again.
    pub(super) fn close_or_reopen(&self) -> Option<Act> {
        match self.stage()? {
            Stage::Open => Some(Act::Close),
            Stage::Closed => Some(Act::Reopen),
            Stage::Merged => None,
        }
    }

    // The files.

    /// Shows the files of a commit, or of the whole review.
    pub(super) fn choose_commit(&mut self, source: &dyn ReviewSource, commit: Option<String>) {
        if self.commit != commit {
            self.commit = commit;
            self.files = Part::default();
            self.show_the_files(source);
            self.read_the_files(source);
        }
    }

    pub(super) fn commit_shown(&self) -> Option<&ReviewCommit> {
        let chosen = self.commit.as_ref()?;
        let mut commits = self.commits.get()?.iter();
        commits.find(|commit| commit.id == *chosen)
    }

    /// The two commits that the shown files are between.
    fn revisions(&self) -> Option<Revisions> {
        let whole = &self.detail.get()?.revisions;
        match &self.commit {
            None => Some(whole.clone()),
            Some(commit) => Some(Revisions {
                base: self.commit_shown()?.parent.clone()?,
                head: commit.clone(),
                ..whole.clone()
            }),
        }
    }

    pub(super) fn all_files(&self) -> &[ReviewFile] {
        self.files.get().map_or(&[], Vec::as_slice)
    }

    fn show_the_files(&mut self, source: &dyn ReviewSource) {
        let selected = self.selected_path();
        let files = self.all_files().iter();
        let paths: Vec<&str> = files.map(|file| file.changed.path.as_str()).collect();
        // The page says how many files there are above them: the row of the root would say it again.
        self.tree = tree_of(&paths).into_iter().skip(1).collect();
        for row in &mut self.tree {
            row.depth -= 1;
        }
        self.read_the_marks(source);
        self.show_the_rows();
        // The same file stays selected; else the first file is.
        let files = self.all_files();
        let row = |wanted: &dyn Fn(&ReviewFile) -> bool| {
            let mut rows = self.visible.iter();
            rows.position(|at| {
                let file = self.tree.get(*at).and_then(|row| row.file);
                file.and_then(|file| files.get(file)).is_some_and(wanted)
            })
        };
        let same = row(&|file| Some(file.changed.path.as_str()) == selected.as_deref());
        self.row = same.or_else(|| row(&|_| true)).unwrap_or(0);
    }

    fn read_the_marks(&mut self, source: &dyn ReviewSource) {
        self.viewed = match self.project() {
            Some(project) => source.viewed(project, self.number, self.all_files()),
            None => Vec::new(),
        };
    }

    fn show_the_rows(&mut self) {
        self.visible = visible_rows(&self.tree, &self.collapsed);
        self.row = self.row.min(self.visible.len().saturating_sub(1));
        self.version += 1;
    }

    pub(super) fn tree_row(&self, row: usize) -> Option<&TreeRow> {
        self.tree.get(*self.visible.get(row)?)
    }

    pub(super) fn is_collapsed(&self, folder: &str) -> bool {
        self.collapsed.contains(folder)
    }

    pub(super) fn select(&mut self, row: usize) {
        self.row = row.min(self.visible.len().saturating_sub(1));
        self.version += 1;
    }

    pub(super) fn toggle_folder(&mut self, row: usize) {
        let folder = self.tree_row(row).and_then(|row| row.folder.clone());
        if let Some((path, _)) = folder {
            if !self.collapsed.remove(&path) {
                self.collapsed.insert(path);
            }
            self.row = row;
            self.show_the_rows();
        }
    }

    /// Right: opens the selected folder, or goes to its first row.
    pub(super) fn expand(&mut self) {
        match self.tree_row(self.row).and_then(|row| row.folder.as_ref()) {
            Some((path, _)) if self.collapsed.contains(path) => self.toggle_folder(self.row),
            Some(_) => self.select(self.row + 1),
            None => {}
        }
    }

    /// Left: closes the selected folder, or goes to the one that the row is in.
    pub(super) fn collapse(&mut self) {
        let Some(row) = self.tree_row(self.row) else {
            return;
        };
        let is_open = |(path, _): &(String, usize)| !self.collapsed.contains(path);
        if row.folder.as_ref().is_some_and(is_open) {
            return self.toggle_folder(self.row);
        }
        let depth = row.depth;
        let above = (0..self.row).rev();
        let mut above = above.filter(|at| self.tree_row(*at).is_some_and(|row| row.depth < depth));
        if let Some(parent) = above.next() {
            self.select(parent);
        }
    }

    pub(super) fn selected_file(&self) -> Option<usize> {
        self.tree_row(self.row)?.file
    }

    pub(super) fn selected_path(&self) -> Option<String> {
        let file = self.all_files().get(self.selected_file()?)?;
        Some(file.changed.path.clone())
    }

    /// Opens the difference of the selected file: it is viewed then.
    pub(super) fn open_diff(&mut self, source: &dyn ReviewSource) {
        let Some((at, revisions)) = self.selected_file().zip(self.revisions()) else {
            return;
        };
        // The tab goes through the files in the order of the tree.
        let rows = self.tree.iter();
        let order: Vec<usize> = rows.filter_map(|row| row.file).collect();
        let files: Vec<ReviewFile> = order
            .iter()
            .filter_map(|file| self.all_files().get(*file).cloned())
            .collect();
        let at = order.iter().position(|file| *file == at).unwrap_or(0);
        source.open_diff(&revisions, &files, at);
        self.mark(source, true);
    }

    // What the person has viewed.

    /// The files of a row: its file, or all the ones in its folder.
    fn files_of(&self, row: usize) -> Vec<usize> {
        let Some(line) = self.tree_row(row) else {
            return Vec::new();
        };
        if let Some(file) = line.file {
            return vec![file];
        }
        let start = self.visible.get(row).copied().unwrap_or_default() + 1;
        let inside = self.tree.get(start..).unwrap_or_default().iter();
        let inside = inside.take_while(|other| other.depth > line.depth);
        inside.filter_map(|row| row.file).collect()
    }

    /// Whether all, none or some of the files of a row are viewed.
    pub(super) fn is_viewed(&self, row: usize) -> Option<bool> {
        let files = self.files_of(row);
        let viewed = files
            .iter()
            .filter(|file| self.viewed.get(**file) == Some(&true));
        match viewed.count() {
            0 => Some(false),
            all if all == files.len() => Some(true),
            _ => None,
        }
    }

    pub(super) fn viewed(&self) -> usize {
        self.viewed.iter().filter(|viewed| **viewed).count()
    }

    /// Marks the files of the selected row.
    pub(super) fn mark(&mut self, source: &dyn ReviewSource, is_viewed: bool) {
        let files = self.files_of(self.row).into_iter();
        let files: Vec<ReviewFile> = files
            .filter_map(|file| self.all_files().get(file).cloned())
            .collect();
        if let Some(project) = self.project() {
            source.set_viewed(project, self.number, &files, is_viewed);
        }
        self.read_the_marks(source);
        self.version += 1;
    }

    pub(super) fn toggle_the_mark(&mut self, source: &dyn ReviewSource) {
        let is_viewed = self.is_viewed(self.row) == Some(true);
        self.mark(source, !is_viewed);
    }
}
