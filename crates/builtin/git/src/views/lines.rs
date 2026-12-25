//! The history of some lines (G47, GT-123, docs/decisions/0198): the commits that changed them, and under the list what
//! the selected one did to them. Enter and two presses open the difference that the commit made to the whole file.

use std::{borrow::Cow, cell::RefCell, rc::Rc, sync::Arc, thread};

use rune::{El, GrowthSpec, Key, KeyEvent, TextStyle, Tx, TxHandler, Waker, col, row, text};
use webcyclone_plugin_api::{
    commands::Argument,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    texts::Message,
    themes::ColorRole,
};
use webcyclone_view_api::{Look, NativeView, NativeViews, Texts, UI_TEXT_SIZE, ViewHost, not_open};

use super::{
    parts::Given,
    rows::{self, List, Place},
    shared::Shared,
};
use crate::{
    diff::Problem,
    lines_history::{Entry, Lines, LinesSource, VIEW},
};

pub const LIST: &str = "git-lines-history";
pub const PATCH: &str = "git-lines-history-patch";
pub const SAYS: &str = "git-lines-history-says";
/// How much of the tab the list has.
const SHARE: f32 = 0.4;
const TINT: f32 = 0.12;

/// The key of the row of a commit.
pub fn commit_key(revision: &str) -> String {
    format!("lines-commit-{revision}")
}

pub fn add_lines_with(views: &mut NativeViews, source: Arc<dyn LinesSource>) {
    NativeViews::add(views, VIEW, move |key: &str| {
        // A key of another version of the plugin names no lines: the tab says that there is nothing.
        let of = Lines::decode(key).unwrap_or(Lines {
            path: key.to_owned(),
            lines: 0..0,
        });
        Box::new(LinesView::new(of, source.clone())) as Box<dyn NativeView>
    });
}

#[derive(Default)]
struct Data {
    read: Option<Result<Vec<Entry>, Problem>>,
}

struct Inner {
    now: Option<Result<Rc<Vec<Entry>>, Problem>>,
    selected: usize,
    note: Option<String>,
    seen: u64,
    given: Given,
}

struct Core {
    of: Lines,
    source: Arc<dyn LinesSource>,
    shared: Arc<Shared<Data>>,
    inner: RefCell<Inner>,
    place: Rc<Place>,
}

pub struct LinesView(Rc<Core>);

impl LinesView {
    pub fn new(of: Lines, source: Arc<dyn LinesSource>) -> Self {
        Self(Rc::new(Core {
            of,
            source,
            shared: Shared::new(Data::default()),
            inner: RefCell::new(Inner {
                now: None,
                selected: 0,
                note: None,
                seen: 0,
                given: Given::default(),
            }),
            place: Rc::default(),
        }))
    }
}

impl Drop for LinesView {
    fn drop(&mut self) {
        self.0.shared.close();
    }
}

impl Core {
    fn step(&self, by: isize) {
        let mut inner = self.inner.borrow_mut();
        let Some(Ok(entries)) = &inner.now else {
            return;
        };
        let last = entries.len().saturating_sub(1);
        inner.selected = inner.selected.saturating_add_signed(by).min(last);
        self.place.show(inner.selected);
    }

    /// The difference that the selected commit made to the whole file.
    fn open(&self) {
        let revision = {
            let inner = self.inner.borrow();
            let Some(Ok(entries)) = &inner.now else {
                return;
            };
            entries
                .get(inner.selected)
                .map(|entry| entry.revision.clone())
        };
        let Some(revision) = revision else {
            return;
        };
        let opening = self.source.open(&self.of, &revision);
        let shared = self.shared.clone();
        thread::Builder::new()
            .name("git.view.lines-open".into())
            .spawn(move || shared.wait_while(opening))
            .expect("a thread for the difference");
    }
}

impl NativeView for LinesView {
    fn title(&self) -> String {
        let core = &self.0;
        let name = core.of.path.rsplit('/').next().unwrap_or(&core.of.path);
        let title = Message::new("lines.title")
            .with("name", name)
            .with("first", (core.of.lines.start + 1).to_string())
            .with("last", core.of.lines.end.to_string());
        core.inner.borrow().given.message(&title)
    }

    fn view(&self, look: &Look) -> El {
        view(&self.0, look)
    }

    fn poll(&self, _now: f64) -> bool {
        let core = &self.0;
        let generation = core.shared.generation();
        let mut inner = core.inner.borrow_mut();
        if generation == inner.seen {
            return false;
        }
        inner.seen = generation;
        if let Some(read) = core.shared.data().read.take() {
            inner.now = Some(read.map(Rc::new));
            inner.selected = 0;
        }
        true
    }

    fn run(&self, command: &str, _args: Vec<Argument>) -> Result<(), ApiError> {
        Err(not_open(command))
    }

    fn connect(&self, wake: Waker) {
        self.0.shared.connect(wake);
        let (shared, source, of) = (
            self.0.shared.clone(),
            self.0.source.clone(),
            self.0.of.clone(),
        );
        // Once: the lines are the ones of the commit that was the last one when the tab was opened.
        thread::Builder::new()
            .name("git.view.lines".into())
            .spawn(move || {
                if let Some(read) = shared.wait_while(source.read(&of)) {
                    shared.change(|data| data.read = Some(read));
                }
            })
            .expect("a thread for the history of the lines");
    }

    fn texts(&self, texts: Texts) {
        self.0.inner.borrow_mut().given.texts = Some(texts);
    }

    fn host(&self, host: Rc<dyn ViewHost>) {
        self.0.inner.borrow_mut().given.host = Some(host);
    }

    fn shown(&self) {
        self.0.place.come_back();
    }

    fn settle(&self, tx: &mut Tx) {
        self.0.place.settle(LIST, tx);
    }

    fn focus_key(&self) -> Option<String> {
        Some(LIST.into())
    }
}

fn view(core: &Rc<Core>, look: &Look) -> El {
    let inner = core.inner.borrow();
    let given = &inner.given;
    let root = col()
        .key("git-lines-history-tab")
        .w_full()
        .h_full()
        .min_h(0.)
        .fill(look.editor_card())
        .font(TextStyle::new(UI_TEXT_SIZE, 400.));
    let says = |message: Message| {
        text(given.message(&message))
            .key(SAYS)
            .role("status")
            .color(look.muted())
            .wrap()
            .padding(16.)
    };
    let entries = match &inner.now {
        None => return root.child(says(Message::new("lines.loading"))),
        Some(Err(problem)) => {
            let reason = match problem {
                Problem::Unreadable(reason) => reason.clone(),
                Problem::NoRepository => given.text("diff.problem.no-repository"),
                other => format!("{other:?}"),
            };
            return root.child(says(Message::new("lines.problem").with("reason", reason)));
        }
        Some(Ok(entries)) if entries.is_empty() => {
            return root.child(says(Message::new("lines.none")));
        }
        Some(Ok(entries)) => entries.clone(),
    };
    let patch = entries.get(inner.selected).map(|entry| entry.patch.clone());
    root.child(
        col()
            .w_full()
            .flex_basis(0.)
            .grow(SHARE)
            .min_h(0.)
            .child(commits(core, &inner, entries, look)),
    )
    .child(
        col()
            .w_full()
            .flex_basis(0.)
            .grow(1. - SHARE)
            .min_h(0.)
            .border_sides([1., 0., 0., 0.], look.border())
            .child(patch_of(
                given,
                patch.unwrap_or_default(),
                inner.selected,
                look,
            )),
    )
}

fn commits(core: &Rc<Core>, inner: &Inner, entries: Rc<Vec<Entry>>, look: &Look) -> El {
    let given = inner.given.clone();
    let list = List {
        key: LIST,
        role: "list",
        label: given.text("lines.commits"),
        contexts: Vec::new(),
        place: &core.place,
    };
    let version = (inner.seen, inner.selected, look.id.clone(), look.dark);
    let (selected, count) = (inner.selected, entries.len());
    let named = entries.clone();
    let (pressed, on_key, look) = (core.clone(), core.clone(), look.clone());
    let build = move |at: usize, focused: bool| {
        let entry = &entries[at];
        let time = jiff::Timestamp::from_second(entry.time).unwrap_or_default();
        let time = jiff::tz::TimeZone::system().to_datetime(time);
        let time = time.strftime("%Y-%m-%d %H:%M").to_string();
        let core = pressed.clone();
        rows::Row {
            spoken: format!("{}, {}, {time}", entry.summary, entry.author),
            icon: Some(Icon::Action(ActionIcon::Commit)),
            label: entry.summary.clone(),
            color: look.text(),
            detail: Some(entry.author.clone()),
            time: Some(time),
            selected: at == selected,
            ..rows::Row::default()
        }
        .draw(&given, &look, focused)
        .on_press(TxHandler::any(move |tx: &mut Tx| {
            tx.focus(LIST, false);
            core.inner.borrow_mut().selected = at;
            if tx.press_clicks() == 2 {
                core.open();
            }
        }))
    };
    list.draw(
        count,
        move |at| commit_key(&named[at].revision),
        build,
        version,
        move |event: &KeyEvent, _| {
            if event.mods.cmd || event.mods.ctrl || event.mods.alt {
                return false;
            }
            match &event.key {
                Key::Up => on_key.step(-1),
                Key::Down => on_key.step(1),
                Key::Enter => on_key.open(),
                _ => return false,
            }
            true
        },
    )
}

/// What a commit did to the lines: the lines that went, the ones that came, the ones around them.
fn patch_of(given: &Given, patch: Vec<String>, of: usize, look: &Look) -> El {
    let style = TextStyle::new(look.code_size, 400.)
        .mono()
        .lh(look.code_line);
    let digit = rune::text::advance("0", style);
    let longest = patch.iter().map(|line| line.chars().count()).max();
    let width = longest.unwrap_or(0) as f32 * digit + 16.;
    let (removed, added) = (
        look.color(ColorRole::Error).alpha(TINT),
        look.color(ColorRole::Success).alpha(TINT),
    );
    let version = (of, patch.len(), look.id.clone(), look.dark);
    let (plain, muted, count) = (look.text(), look.muted(), patch.len());
    let lines = col()
        .key("git-lines-history-lines")
        .w(width)
        .min_w_frac(1.)
        .growth(GrowthSpec::default())
        .selection_group(true)
        .selection_color(look.color(ColorRole::Selection))
        .virtual_rows_erased(
            count,
            look.code_line,
            |_, at| Cow::Owned(format!("patch-{at}")),
            move |_, at| {
                let line = &patch[at];
                let (ground, color) = match line.chars().next() {
                    Some('-') => (Some(removed), plain),
                    Some('+') => (Some(added), plain),
                    Some('@') => (None, muted),
                    _ => (None, plain),
                };
                let words = text(line.clone())
                    .font(style)
                    .color(color)
                    .nowrap()
                    .selectable(true);
                let shown = row().px(8.).h(style.line_px()).w_full().child(words);
                match ground {
                    Some(ground) => shown.fill(ground),
                    None => shown,
                }
            },
        )
        .virtual_rows_version(version);
    let viewport = col()
        .key(PATCH)
        .role("region")
        .label(given.text("lines.patch"))
        .w_full()
        .h_full()
        .scroll_xy()
        .child(lines);
    given.scroll_bar(viewport, true, look)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use rune::Runtime;
    use webcyclone_plugin_api::BoxFuture;

    use super::*;
    use crate::{
        diff::Changes,
        views::testing::{
            SIZE, Stage, double_click, focus, found, is_selected, label, press, stage_of,
            wait_until,
        },
    };

    struct Fake {
        changes: Arc<Changes>,
        entries: Mutex<Result<Vec<Entry>, Problem>>,
        opened: Mutex<Vec<String>>,
    }

    impl LinesSource for Fake {
        fn read(&self, _: &Lines) -> BoxFuture<'static, Result<Vec<Entry>, Problem>> {
            Box::pin(std::future::ready(self.entries.lock().unwrap().clone()))
        }

        fn changes(&self) -> &Arc<Changes> {
            &self.changes
        }

        fn open(&self, _: &Lines, revision: &str) -> BoxFuture<'static, Result<(), ApiError>> {
            self.opened.lock().unwrap().push(revision.to_owned());
            Box::pin(std::future::ready(Ok(())))
        }
    }

    fn open(entries: Result<Vec<Entry>, Problem>) -> (Runtime<Stage>, Arc<Fake>) {
        let source = Arc::new(Fake {
            changes: Changes::new(),
            entries: Mutex::new(entries),
            opened: Mutex::default(),
        });
        let of = Lines {
            path: "src/a.ts".into(),
            lines: 1..3,
        };
        let view = Rc::new(LinesView::new(of, source.clone()));
        assert_eq!(view.0.of.encode(), "1-3:src/a.ts");
        let (mut rt, _) = stage_of(view, SIZE, false);
        wait_until(&mut rt, "the history", |rt| {
            label(rt, SAYS).is_none_or(|says| !says.starts_with("Reading"))
        });
        (rt, source)
    }

    fn entry(revision: &str, summary: &str, patch: &[&str]) -> Entry {
        Entry {
            revision: revision.into(),
            author: "Anna".into(),
            time: 1_798_113_600,
            summary: summary.into(),
            patch: patch.iter().map(|line| (*line).to_owned()).collect(),
        }
    }

    /// GT-123: the commits that changed the lines, the one that is selected with what it did; Enter and two presses open the
    /// difference of the whole file.
    #[test]
    fn g47_gt123_the_history_of_the_selected_lines() {
        let entries = vec![
            entry("bbbb", "Second", &["@@ -2 +2 @@", "-two", "+TWO"]),
            entry("aaaa", "First", &["@@ -0,0 +2 @@", "+two"]),
        ];
        let (mut rt, source) = open(Ok(entries));
        assert_eq!(rt.state.view.title(), "History of a.ts: 2–3");
        let patch = |rt: &Runtime<Stage>| {
            let elements = rt.elements().into_iter();
            let lines = elements.filter(|it| it.path.contains("git-lines-history-lines/"));
            lines.filter_map(|line| line.text).collect::<Vec<_>>()
        };
        assert!(is_selected(&rt, &commit_key("bbbb")));
        assert_eq!(patch(&rt), ["@@ -2 +2 @@", "-two", "+TWO"]);
        focus(&mut rt, LIST);
        press(&mut rt, Key::Down);
        press(&mut rt, Key::Down);
        assert!(is_selected(&rt, &commit_key("aaaa")));
        assert_eq!(patch(&rt), ["@@ -0,0 +2 @@", "+two"]);
        press(&mut rt, Key::Enter);
        double_click(&mut rt, &commit_key("bbbb"));
        assert_eq!(*source.opened.lock().unwrap(), ["aaaa", "bbbb"]);
    }

    /// GT-123: lines without a history say so, and what git refuses is said in its words.
    #[test]
    fn g47_gt123_what_has_no_history_is_said() {
        let (rt, _) = open(Ok(Vec::new()));
        assert_eq!(
            label(&rt, SAYS).as_deref(),
            Some("No commit changed these lines.")
        );
        assert!(found(&rt, LIST).is_none());
        let (rt, _) = open(Err(Problem::Unreadable("fatal: no such file".into())));
        assert!(label(&rt, SAYS).unwrap().contains("fatal: no such file"));
    }
}
