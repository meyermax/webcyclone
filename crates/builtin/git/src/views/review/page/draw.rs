//! The drawing of the page of a merge request (G28, GT-183, GT-184, GT-187, GT-188): the head with what it is and what the
//! person does with it, the fields of the merge, and the files under it. The conversation is in [`super::timeline`].
//!
//! Keys in the files: Up and Down, Page Up and Page Down, Home and End; Right and Left open and close a folder; Enter and
//! a double click open the difference; Space marks as viewed. In the message of the merge Cmd+Enter merges, Escape
//! leaves.

use std::rc::Rc;

use rune::{
    Color, El, Key, KeyEvent, KeyHandler, PointerHandler, TextEdit, TextStyle, Tx, TxHandler, col,
    el, row, text, text_input,
};
use webcyclone_plugin_api::{icons::Icon, texts::Message, themes::ColorRole};
use webcyclone_view_api::{
    Glyph, Look, Says as _, UI_TEXT_SIZE,
    controls::{self, Face},
};

use super::{
    super::{
        super::{
            jira::words_of,
            log::write_date,
            parts::{BOX, Given, SMALL_TEXT, checkbox, flag, of_change, small},
            rows::{Arrow, List, Row},
        },
        draw::{plate, pressed},
    },
    Core,
    model::{Half, Merging, Model},
    timeline,
};
use crate::{
    commit::Check,
    review::{
        commands::{
            APPROVE, ASK_AGAIN, ASK_FOR_CHANGES, BROWSE, CHECKOUT, CHOOSE_COMMIT, CLOSE,
            COPY_ADDRESS, FILES_KEY, LOG_IN, MERGE, OPEN_ISSUE, OPEN_PIPELINE, POST, REBASE,
            REFRESH, REOPEN, REQUEST, RESOLVE, REVIEW_MYSELF, SHOW_IN_LOG, TAKE_APPROVAL_BACK,
            TOGGLE_VIEWED,
        },
        detail::{Act, Detail, Obstacle, Progress, Reviewer, Verdict},
        model::Stage,
        said,
    },
};

/// The key of the whole page.
pub(super) const ROOT: &str = "git-review";
/// The files: they take the focus.
pub const FILES: &str = "git-review-files";
/// What the merge request is now: open, a draft, merged, closed.
pub const STATE: &str = "git-review-state";
/// What the page is at, and why the server did not do what the person asked for.
pub const STATUS: &str = "git-review-status";
pub const REFUSAL: &str = "git-review-refusal";
/// The fields of the merge: the message, the two flags and the buttons.
pub const MESSAGE: &str = "git-review-message";
pub const SQUASH: &str = "git-review-squash";
pub const REMOVE_SOURCE: &str = "git-review-remove-source";
pub const MERGE_NOW: &str = "git-review-merge-now";
pub const CANCEL_MERGE: &str = "git-review-cancel-merge";

/// The key of the button of a command.
pub fn button_key(command: &str) -> String {
    format!("git-review-button:{command}")
}
/// The key of a row of the files, and of the mark of a viewed one.
pub fn file_key(row: usize) -> String {
    format!("git-review-file-{row}")
}
pub fn viewed_key(row: usize) -> String {
    format!("git-review-viewed-{row}")
}
/// The key of a reviewer, by the id on the server; the button that asks them again has `-again` after it.
pub fn reviewer_key(person: u64) -> String {
    format!("git-review-reviewer-{person}")
}
/// The key of an issue of Jira, by its number.
pub fn issue_key(key: &str) -> String {
    format!("git-review-issue:{key}")
}
pub const fn files_tab() -> &'static str {
    "git-review-tab-files"
}
pub const fn timeline_tab() -> &'static str {
    "git-review-tab-timeline"
}

const TITLE: TextStyle = TextStyle::new(16., 600.);
/// The height of the bar over the files.
const BAR: f32 = 32.;
/// The height of the field of the message: four lines.
const FIELD: f32 = 88.;

/// The fields of the page, which the view keeps.
pub(super) struct Fields<'a> {
    pub(super) message: &'a TextEdit,
    pub(super) comment: &'a TextEdit,
}

pub(super) fn view(core: &Rc<Core>, fields: &Fields<'_>, look: &Look) -> El {
    let given = &core.given.borrow();
    let model = &*core.model.borrow();
    let page = col()
        .key(ROOT)
        .role("region")
        .label(given.text("review.page"))
        .w_full()
        .h_full()
        .min_h(0.)
        .font(TextStyle::new(UI_TEXT_SIZE, 400.))
        .color(look.text());
    let Some(detail) = model.detail.get() else {
        return page.child(in_place(core, given, model, look));
    };
    let mut page = page.child(head(core, given, model, detail, look));
    if let Some(merging) = model.merging {
        page = page.child(fields_of_the_merge(
            core,
            given,
            merging,
            fields.message,
            look,
        ));
    }
    page.child(bar(core, given, model, look))
        .child(match model.half {
            Half::Files => files(core, given, model, look),
            Half::Timeline => timeline::view(core, given, model, detail, fields.comment, look),
        })
}

/// The words in the place of the page while there is nothing to show; they take the focus as the files do.
fn in_place(core: &Rc<Core>, given: &Given, model: &Model, look: &Look) -> El {
    let (role, words) = match model.detail.trouble() {
        _ if model.is_without_a_server() => ("status", given.text("review.logged-out")),
        Some(trouble) => ("alert", given.message(&said(trouble))),
        None => ("status", given.text("reviews.reading")),
    };
    let button = match (role, model.is_without_a_server()) {
        (_, true) => Some((LOG_IN, "reviews.log-in")),
        ("alert", _) => Some((REFRESH, "review.try-again")),
        _ => None,
    };
    let words = text(words).key(STATUS).role(role).color(look.muted());
    let button = button.map(|(command, title)| act(core, given, look, command, title, Face::Plain));
    let content = col()
        .padding(16.)
        .gap(12.)
        .child(words.wrap())
        .children(button.map(|button| row().child(button)));
    the_files(core, given).around(content, |_, _| false)
}

fn the_files<'a>(core: &'a Core, given: &Given) -> List<'a> {
    List {
        key: FILES,
        role: "tree",
        label: given.text("review.files-label"),
        contexts: vec![FILES_KEY],
        place: &core.files,
    }
}

/// A button that runs a command of the page; `title`: the key of its text.
pub(super) fn act(
    core: &Rc<Core>,
    given: &Given,
    look: &Look,
    command: &'static str,
    title: &str,
    face: Face,
) -> El {
    let title = given.text(title);
    let help = given.tooltip(&title, command);
    let button = controls::button(
        &button_key(command),
        title,
        face,
        look,
        core.command(command),
    );
    controls::small(button).help(help).shrink_by(0.)
}

// The head.

fn line() -> El {
    row().w_full().min_w(0.).gap(6.).center_y().flex_wrap()
}

fn head(core: &Rc<Core>, given: &Given, model: &Model, detail: &Detail, look: &Look) -> El {
    let review = &detail.review;
    let number = format!("{}{}", model.prefix(), review.number);
    let title = text(review.title.clone())
        .font(TITLE)
        .wrap()
        .selectable(true)
        .min_w(0.)
        .shrink();
    let title = row()
        .w_full()
        .min_w(0.)
        .gap(8.)
        .child(title)
        .child(text(number).font(TITLE).color(look.muted()).shrink_by(0.));
    let mut head = col()
        .key("git-review-head")
        .w_full()
        .shrink_by(0.)
        .px(12.)
        .py(10.)
        .gap(8.)
        .border_sides([0., 0., 1., 0.], look.border())
        .child(title)
        .child(what_it_is(core, given, detail, look))
        .children(issues(core, given, model, look))
        .child(checks(core, given, detail, look));
    if detail.approvals.is_some() || !detail.reviewers.is_empty() {
        head = head.child(reviewers(core, given, model, detail, look));
    }
    head = head.child(buttons(core, given, model, detail, look));
    let refusal = model.refusal.as_ref().or(model.detail.stale.as_ref());
    let refusal = refusal.map(|trouble| given.message(&said(trouble)));
    // What the server could not do some time ago is said while nothing newer is.
    let refusal = refusal.or_else(|| {
        let failed = Message::new("review.failed").with("reason", detail.failure.as_deref()?);
        Some(given.message(&failed))
    });
    head.children(refusal.map(|words| {
        let words = text(words).key(REFUSAL).role("alert").w_full().wrap();
        words.selectable(true).color(look.color(ColorRole::Error))
    }))
}

/// Its state, who made it, the branches and when it changed.
fn what_it_is(core: &Rc<Core>, given: &Given, detail: &Detail, look: &Look) -> El {
    let review = &detail.review;
    let (state, color) = match review.stage {
        Stage::Open if review.is_draft => ("reviews.draft", look.muted()),
        Stage::Open => ("reviews.open", look.color(ColorRole::Success)),
        Stage::Merged => ("reviews.merged", look.accent()),
        Stage::Closed => ("reviews.closed", look.color(ColorRole::Error)),
    };
    let state = given.text(state);
    let branches = Message::new("review.branches")
        .with("source", review.source.as_str())
        .with("target", review.target.as_str());
    let updated = write_date(review.updated, core.zone.as_ref(), given, None);
    let updated = Message::new("review.updated").with("date", updated);
    let muted = |words: String| small(words, look.muted()).truncate().min_w(0.).shrink();
    line()
        .child(
            plate(state.clone(), color)
                .key(STATE)
                .label(state)
                .shrink_by(0.),
        )
        .child(muted(review.author.shown().to_owned()))
        .child(
            small(given.message(&branches), look.text())
                .selectable(true)
                .truncate()
                .min_w(0.)
                .shrink(),
        )
        .child(muted(given.message(&updated)))
}

/// The issues of Jira that it names (G55): what each is stands under the pointer, a press opens it in the browser.
fn issues(core: &Rc<Core>, given: &Given, model: &Model, look: &Look) -> Option<El> {
    let cards = model.cards.iter().map(|card| {
        let (spoken, color) = words_of(card, given, look);
        let words = format!("{} {}", card.key, card.title);
        let (open, address) = (core.clone(), card.address.clone());
        pressed(issue_key(&card.key), look)
            .label(spoken.clone())
            .help(spoken)
            .min_w(0.)
            .shrink()
            .child(
                small(words, look.accent())
                    .truncate()
                    .min_w(0.)
                    .shrink()
                    .a11y_hidden(),
            )
            .child(
                plate(card.status.clone(), color)
                    .shrink_by(0.)
                    .a11y_hidden(),
            )
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                let state = open.source.state();
                state.wants_the_page(Some(address.clone()));
                open.run_command(OPEN_ISSUE, tx);
            }))
    });
    (!model.cards.is_empty()).then(|| line().children(cards))
}

/// What the pipeline says, and all that keeps the review from being merged.
fn checks(core: &Rc<Core>, given: &Given, detail: &Detail, look: &Look) -> El {
    let mut checks = line();
    if let Some(pipeline) = &detail.pipeline {
        let (words, color) = of_progress(pipeline.progress, look);
        checks = checks.child(plate(given.text(words), color).shrink_by(0.));
        if !pipeline.address.is_empty() {
            checks = checks.child(link(core, given, look, OPEN_PIPELINE, "review.details"));
        }
    }
    let is_open = detail.review.stage == Stage::Open;
    if is_open && detail.obstacles.is_empty() && detail.can_merge {
        let color = look.color(ColorRole::Success);
        checks = checks.child(plate(given.text("review.ready"), color).shrink_by(0.));
    }
    for obstacle in &detail.obstacles {
        let color = match obstacle {
            Obstacle::Checking => look.muted(),
            Obstacle::Conflicts | Obstacle::ChangesRequested => look.color(ColorRole::Error),
            _ => look.color(ColorRole::Warning),
        };
        checks = checks.child(plate(given.message(&of_obstacle(obstacle)), color).shrink_by(0.));
        // The branch of a fork is not one that the person pushes to.
        if *obstacle == Obstacle::Conflicts && !detail.review.is_of_a_fork {
            checks = checks.child(link(core, given, look, RESOLVE, "review.resolve"));
        }
    }
    if detail.is_rebasing {
        checks = checks.child(small(given.text("review.rebasing"), look.muted()).role("status"));
    }
    checks
}

fn of_progress(progress: Progress, look: &Look) -> (&'static str, Color) {
    match progress {
        Progress::Waiting => ("review.pipeline-waiting", look.muted()),
        Progress::Running => ("review.pipeline-running", look.accent()),
        Progress::Passed => ("review.pipeline-passed", look.color(ColorRole::Success)),
        Progress::Failed => ("review.pipeline-failed", look.color(ColorRole::Error)),
        Progress::Cancelled => ("review.pipeline-cancelled", look.muted()),
        Progress::Skipped => ("review.pipeline-skipped", look.muted()),
        Progress::Manual => ("review.pipeline-manual", look.color(ColorRole::Warning)),
    }
}

fn of_obstacle(obstacle: &Obstacle) -> Message {
    match obstacle {
        Obstacle::Draft => Message::new("review.is-draft"),
        Obstacle::Conflicts => Message::new("review.has-conflicts"),
        Obstacle::NeedsRebase(0) => Message::new("review.needs-rebase"),
        Obstacle::NeedsRebase(behind) => {
            Message::new("review.needs-rebase-behind").with("count", behind.to_string())
        }
        Obstacle::Checks => Message::new("review.needs-checks"),
        Obstacle::Conversations => Message::new("review.has-conversations"),
        Obstacle::Approvals(0) => Message::new("review.needs-approval"),
        Obstacle::Approvals(left) => {
            Message::new("review.needs-approvals").with("count", left.to_string())
        }
        Obstacle::ChangesRequested => Message::new("review.changes-requested"),
        Obstacle::Checking => Message::new("review.checking"),
        Obstacle::NotAllowed => Message::new("review.not-allowed"),
        Obstacle::Rules => Message::new("review.needs-the-rules"),
        Obstacle::Other(name) => Message::new("review.not-ready").with("reason", name.as_str()),
    }
}

/// Words that run a command, beside what they are about.
fn link(core: &Rc<Core>, given: &Given, look: &Look, command: &'static str, title: &str) -> El {
    let title = given.text(title);
    pressed(button_key(command), look)
        .label(title.clone())
        .help(given.tooltip(&title, command))
        .shrink_by(0.)
        .child(small(title, look.accent()).a11y_hidden())
        .on_press(core.command(command))
}

/// Who reviews it and what they said; who approved it without being asked.
fn reviewers(core: &Rc<Core>, given: &Given, model: &Model, detail: &Detail, look: &Look) -> El {
    let is_open = detail.review.stage == Stage::Open;
    let title = small(given.text("review.reviewers-label"), look.muted()).shrink_by(0.);
    let mut line = line().child(title);
    let own = detail.reviewers.iter();
    line = line.children(own.map(|one| reviewer(core, given, one, is_open, look)));
    let approved = detail.approvals.iter().flat_map(|approvals| &approvals.by);
    let others = approved.filter(|by| detail.reviewers.iter().all(|one| one.person.id != by.id));
    line = line.children(others.map(|person| {
        let one = Reviewer {
            person: person.clone(),
            verdict: Verdict::Approved,
        };
        reviewer(core, given, &one, false, look)
    }));
    if !is_open {
        return line;
    }
    line = line.child(link(core, given, look, REQUEST, "review.request"));
    if model.review_myself().is_some() {
        line = line.child(link(core, given, look, REVIEW_MYSELF, "review.myself"));
    }
    line
}

/// A reviewer: the name and the verdict; one who said something can be asked again.
fn reviewer(core: &Rc<Core>, given: &Given, one: &Reviewer, is_open: bool, look: &Look) -> El {
    let (verdict, color) = match one.verdict {
        Verdict::Waits => ("review.waits", look.muted()),
        Verdict::Commented => ("review.commented", look.text()),
        Verdict::AsksForChanges => ("review.asks-for-changes", look.color(ColorRole::Error)),
        Verdict::Approved => ("review.approved", look.color(ColorRole::Success)),
    };
    let spoken = Message::new("review.reviewer")
        .with("person", one.person.shown())
        .with("verdict", given.text(verdict));
    let spoken = given.message(&spoken);
    let key = reviewer_key(one.person.id);
    let mut shown = row()
        .key(key.clone())
        .label(spoken.clone())
        .help(spoken)
        .shrink_by(0.)
        .center_y()
        .child(plate(one.person.shown().to_owned(), color).a11y_hidden());
    if one.verdict == Verdict::Approved {
        let mark = given.glyph_of(Glyph::Check, SMALL_TEXT, look, Some(color));
        shown = shown.gap(2.).child(mark.a11y_hidden());
    }
    if !is_open || one.verdict == Verdict::Waits {
        return shown;
    }
    let title = given.text("commands.review-ask-again");
    let (again, person) = (core.clone(), one.person.id);
    let picture = given.glyph_of(Glyph::Update, SMALL_TEXT, look, Some(look.muted()));
    shown.child(
        pressed(format!("{key}-again"), look)
            .label(title.clone())
            .help(given.tooltip(&title, ASK_AGAIN))
            .child(picture.a11y_hidden())
            .on_press(TxHandler::any(move |_tx: &mut Tx| {
                let act = again.model.borrow().ask_again(person);
                again.act(act);
            })),
    )
}

/// What the person does with it. While the server is at one thing the others wait.
fn buttons(core: &Rc<Core>, given: &Given, model: &Model, detail: &Detail, look: &Look) -> El {
    let act = |command, title: &str, face| act(core, given, look, command, title, face);
    let mut acts = Vec::new();
    match model.approval() {
        Some(Act::TakeApprovalBack) => {
            let title = "commands.review-take-approval-back";
            acts.push(act(TAKE_APPROVAL_BACK, title, Face::Plain));
        }
        Some(_) => acts.push(act(APPROVE, "commands.review-approve", Face::Plain)),
        None => {}
    }
    if model.asks_for_changes_of().is_some() {
        let title = "commands.review-ask-for-changes";
        acts.push(act(ASK_FOR_CHANGES, title, Face::Plain));
    }
    if model.may_merge() && model.merging.is_none() {
        acts.push(act(MERGE, "commands.review-merge", Face::Main));
    }
    let behind = |one: &Obstacle| matches!(one, Obstacle::NeedsRebase(_));
    if detail.obstacles.iter().any(behind) && !detail.is_rebasing {
        acts.push(act(REBASE, "commands.review-rebase", Face::Plain));
    }
    if model.post().is_some() {
        acts.push(act(POST, "commands.review-post", Face::Plain));
    }
    match model.close_or_reopen() {
        Some(Act::Close) => acts.push(act(CLOSE, "commands.review-close", Face::Plain)),
        Some(_) => acts.push(act(REOPEN, "commands.review-reopen", Face::Plain)),
        None => {}
    }
    if model.is_acting() {
        let working = small(given.text("review.working"), look.muted());
        acts = vec![working.key(STATUS).role("status")];
    }
    line()
        .role("toolbar")
        .label(given.text("review.actions"))
        .children(acts)
        .child(act(CHECKOUT, "commands.review-checkout", Face::Ghost))
        .child(act(SHOW_IN_LOG, "commands.review-show-in-log", Face::Ghost))
        .child(act(BROWSE, "commands.review-browse", Face::Ghost))
        .child(act(COPY_ADDRESS, "commands.review-copy-url", Face::Ghost))
}

// The merge.

fn fields_of_the_merge(
    core: &Rc<Core>,
    given: &Given,
    merging: Merging,
    message: &TextEdit,
    look: &Look,
) -> El {
    let title = given.text("review.merge-message");
    let input = text_input(message, controls::TEXT)
        .key(MESSAGE)
        .label(title)
        .placeholder(given.text("review.merge-message-hint"), look.muted())
        .return_inserts_newline(true)
        .w_full()
        .min_h(FIELD - 2.)
        .px(10.)
        .py(8.)
        .color(look.text());
    let input = match &given.host {
        Some(host) => host.field(MESSAGE, input),
        None => input,
    };
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, _tx: &mut Tx| {
        match event.key {
            Key::Enter if event.mods.cmd || event.mods.ctrl => merge_now(&keys),
            Key::Escape => leave_the_merge(&keys),
            _ => return false,
        }
        true
    };
    let input = input.on_input_key_handler(KeyHandler::any(on_key));
    let place = col()
        .key("git-review-message-place")
        .w_full()
        .h(FIELD)
        .radius(controls::RADIUS)
        .clip_rounded(controls::RADIUS)
        .fill(look.field())
        .border(1., look.field_border())
        .scroll(rune::ScrollSpec::default())
        .child(input);
    let flags = line()
        .gap(16.)
        .child(switch(core, given, look, SQUASH, merging.squash))
        .child(switch(
            core,
            given,
            look,
            REMOVE_SOURCE,
            merging.removes_source,
        ));
    let title = match merging.squash {
        true => "review.squash-and-merge",
        false => "review.merge-now",
    };
    let (now, leave) = (core.clone(), core.clone());
    let now = TxHandler::any(move |_tx: &mut Tx| merge_now(&now));
    let leave = TxHandler::any(move |_tx: &mut Tx| leave_the_merge(&leave));
    let is_acting = core.model.borrow().is_acting();
    let main = match is_acting {
        true => controls::idle_button(MERGE_NOW, given.text(title), Face::Main, look),
        false => controls::button(MERGE_NOW, given.text(title), Face::Main, look, now),
    };
    let cancel = given.text("reviews.cancel");
    let cancel = controls::button(CANCEL_MERGE, cancel, Face::Plain, look, leave);
    col()
        .key("git-review-merging")
        .role("group")
        .label(given.text("review.merging"))
        .w_full()
        .shrink_by(0.)
        .padding(12.)
        .gap(8.)
        .border_sides([0., 0., 1., 0.], look.border())
        .child(given.scroll_bar(place, false, look))
        .child(flags)
        .child(line().child(main).child(cancel))
}

fn merge_now(core: &Core) {
    core.ask(super::Wants::Merge);
}

fn leave_the_merge(core: &Core) {
    core.model.borrow_mut().merging = None;
    core.focus.set(Some(FILES));
    core.alarm.ring();
}

/// One of the two flags of the merge.
fn switch(core: &Rc<Core>, given: &Given, look: &Look, key: &'static str, is_on: bool) -> El {
    let check = match is_on {
        true => Check::Checked,
        false => Check::Unchecked,
    };
    let label = given.text(match key {
        SQUASH => "review.squash",
        _ => "review.remove-source",
    });
    let toggle = core.clone();
    checkbox(row().key(key), check)
        .label(label.clone())
        .shrink_by(0.)
        .gap(6.)
        .center_y()
        .focusable(true)
        .keyboard_focus_only()
        .press_on_return()
        .child(flag(given, check, true, BOX, look).a11y_hidden())
        .child(text(label).nowrap().a11y_hidden())
        .on_press(TxHandler::any(move |_tx: &mut Tx| {
            if let Some(merging) = &mut toggle.model.borrow_mut().merging {
                match key {
                    SQUASH => merging.squash = !merging.squash,
                    _ => merging.removes_source = !merging.removes_source,
                }
            }
        }))
}

// The bar over the files and the timeline.

fn bar(core: &Rc<Core>, given: &Given, model: &Model, look: &Look) -> El {
    let count = |of: Option<usize>| of.map(|count| count.to_string());
    let files = count(model.files.get().map(Vec::len));
    let entries = count(model.timeline.get().map(Vec::len));
    let mut bar = row()
        .key("git-review-bar")
        .role("toolbar")
        .label(given.text("review.bar"))
        .w_full()
        .h(BAR)
        .shrink_by(0.)
        .px(6.)
        .gap(4.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .child(tab(core, given, look, Half::Files, files))
        .child(tab(core, given, look, Half::Timeline, entries))
        .child(el().grow(1.));
    if model.half == Half::Timeline {
        return bar.children(timeline::bar(core, given, model, look));
    }
    let all = model.all_files().len();
    if all > 0 {
        let viewed = Message::new("review.viewed")
            .with("count", model.viewed().to_string())
            .with("all", all.to_string());
        bar = bar.child(small(given.message(&viewed), look.muted()).shrink_by(0.));
    }
    let shown = match model.commit_shown() {
        Some(commit) => commit.subject.clone(),
        None => given.text("review.all-commits"),
    };
    let title = Message::new("review.changes-of").with("commits", shown.as_str());
    let title = given.message(&title);
    let arrow = given.glyph_of(Glyph::Expanded, SMALL_TEXT, look, Some(look.muted()));
    let words = small(shown, look.text()).truncate();
    bar.child(
        pressed(button_key(CHOOSE_COMMIT), look)
            .label(title.clone())
            .help(given.tooltip(&title, CHOOSE_COMMIT))
            .min_w(0.)
            .shrink()
            .child(words.min_w(0.).shrink().a11y_hidden())
            .child(row().shrink_by(0.).child(arrow).a11y_hidden())
            .on_press(core.command(CHOOSE_COMMIT)),
    )
}

fn tab(core: &Rc<Core>, given: &Given, look: &Look, half: Half, count: Option<String>) -> El {
    let (key, title) = match half {
        Half::Files => (files_tab(), "review.files"),
        Half::Timeline => (timeline_tab(), "review.timeline"),
    };
    let is_on = core.model.borrow().half == half;
    let title = given.text(title);
    let label = match &count {
        Some(count) => format!("{title} {count}"),
        None => title,
    };
    let show = core.clone();
    let button = pressed(key.to_owned(), look)
        .role("tab")
        .label(label.clone())
        .says_selected(is_on)
        .shrink_by(0.)
        .child(small(label, look.text()).a11y_hidden())
        .on_press(TxHandler::any(move |_tx: &mut Tx| show.show(half)));
    match is_on {
        true => button.fill(look.selected_row()),
        false => button,
    }
}

// The files.

fn files(core: &Rc<Core>, given: &Given, model: &Model, look: &Look) -> El {
    let keys = core.clone();
    let on_key = move |event: &KeyEvent, _tx: &mut Tx| key_in_the_files(&keys, event);
    let count = model.visible.len();
    if count == 0 {
        let (role, words) = match (model.files.trouble(), model.files.get()) {
            (Some(trouble), _) => ("alert", given.message(&said(trouble))),
            (None, None) => ("status", given.text("reviews.reading")),
            (None, Some(_)) => ("status", given.text("review.no-files")),
        };
        let words = text(words).role(role).color(look.muted());
        let list = the_files(core, given).around(words.wrap().padding(16.), on_key);
        return given.scroll_bar(list, false, look);
    }
    let (rows, row_given, row_look) = (core.clone(), given.clone(), look.clone());
    let list = the_files(core, given).draw(
        count,
        file_key,
        move |index, focused| file(&rows, index, focused, &row_given, &row_look),
        (model.version, look.id.clone(), look.dark),
        on_key,
    );
    given.scroll_bar(list, false, look)
}

fn file(core: &Rc<Core>, index: usize, focused: bool, given: &Given, look: &Look) -> El {
    let model = core.model.borrow();
    let Some(line) = model.tree_row(index) else {
        return row();
    };
    let is_viewed = model.is_viewed(index);
    let mut drawn = Row {
        depth: line.depth,
        label: line.name.clone(),
        color: look.text(),
        selected: model.row == index,
        flag: Some(mark(core, given, index, is_viewed, look)),
        ..Row::default()
    };
    if let Some((path, count)) = &line.folder {
        let count = count.to_string();
        let spoken = Message::new("log.change.folder")
            .with("name", line.name.as_str())
            .with("count", count.as_str());
        drawn.spoken = given.message(&spoken);
        drawn.counts = Some(count);
        drawn.icon = Some(Icon::Directory);
        let toggle = core.clone();
        drawn.arrow = Some(Arrow {
            key: format!("{}-arrow", file_key(index)),
            expanded: !model.is_collapsed(path),
            press: TxHandler::any(move |tx: &mut Tx| {
                toggle.model.borrow_mut().toggle_folder(index);
                tx.focus(FILES, false);
            }),
        });
    }
    if let Some(file) = line.file.and_then(|file| model.all_files().get(file)) {
        let changed = &file.changed;
        let (role, spoken) = of_change(changed.kind);
        drawn.color = look.color(role);
        drawn.spoken = given.message(&Message::new(spoken).with("name", line.name.as_str()));
        drawn.icon = Some(Icon::File(changed.path.clone()));
        let old = changed.old_path.as_deref();
        let from = old.map(|old| Message::new("log.renamed-from").with("path", old));
        drawn.detail = from.map(|from| given.message(&from));
        drawn.description = drawn.detail.clone();
    }
    let (press, menu) = (core.clone(), core.clone());
    drawn
        .draw(given, look, focused)
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            press.select(index);
            tx.focus(FILES, false);
            if tx.press_clicks() == 2 {
                press.open_diff();
            }
        }))
        .on_secondary_press_local_handler(PointerHandler::any(move |press, tx: &mut Tx| {
            menu.select(index);
            let at = press.window();
            menu.open_menu((at.x, at.y), tx);
        }))
}

/// The mark of a viewed file, or of the ones of a folder.
fn mark(core: &Rc<Core>, given: &Given, index: usize, is_viewed: Option<bool>, look: &Look) -> El {
    let check = match is_viewed {
        Some(true) => Check::Checked,
        Some(false) => Check::Unchecked,
        None => Check::Partial,
    };
    let title = given.text("review.is-viewed");
    let toggle = core.clone();
    // The press leaves the focus in the list: Space goes on to act on the selected row.
    let mark = checkbox(flag(given, check, true, BOX, look), check)
        .key(viewed_key(index))
        .label(title.clone())
        .help(given.tooltip(&title, TOGGLE_VIEWED))
        .keyboard_focus_only()
        .tab_index(-1)
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            toggle.select(index);
            toggle.model.borrow_mut().toggle_the_mark(&*toggle.source);
            tx.focus(FILES, false);
        }));
    row().pr(4.).child(mark)
}

fn key_in_the_files(core: &Core, event: &KeyEvent) -> bool {
    if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.shift {
        return false;
    }
    let page = core.files.page();
    let row = core.model.borrow().row;
    match &event.key {
        Key::Up => core.select(row.saturating_sub(1)),
        Key::Down => core.select(row + 1),
        Key::PageUp => core.select(row.saturating_add_signed(-page)),
        Key::PageDown => core.select(row.saturating_add_signed(page)),
        Key::Home => core.select(0),
        Key::End => core.select(usize::MAX),
        Key::Right | Key::Left => {
            let mut model = core.model.borrow_mut();
            match event.key {
                Key::Right => model.expand(),
                _ => model.collapse(),
            }
            core.files.show(model.row);
        }
        Key::Enter => {
            let is_folder = core.model.borrow().selected_file().is_none();
            match is_folder {
                true => core.model.borrow_mut().toggle_folder(row),
                false => core.open_diff(),
            }
        }
        _ => return false,
    }
    true
}
