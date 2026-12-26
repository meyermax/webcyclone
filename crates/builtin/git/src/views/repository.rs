//! The tab of the files of the project at a commit (G43, GT-88, docs/decisions/0197): the tree of the commit, whose folders
//! are read when they are opened. A file opens as it was then; its menu has what is done with a file of a commit (G14).

use std::{
    cell::RefCell,
    collections::{BTreeMap, HashSet},
    rc::Rc,
    sync::Arc,
};

use rune::{
    El, Key, KeyEvent, PointerHandler, TextStyle, Tx, TxHandler, Waker, col, el, row, text,
};
use webcyclone_plugin_api::{
    BoxFuture,
    errors::ApiError,
    icons::{ActionIcon, Icon},
    texts::Message,
};
use webcyclone_view_api::{Look, MenuLine, UI_TEXT_SIZE, not_open};

use super::{
    alarm::Alarm,
    parts::{Given, Picture, Tool, bar_height, small},
    rows::{Arrow, List, Place, Row},
};
use crate::{
    history::{file, show::CLOSE, shown},
    log::{
        ChangeKind, ChangedFile, Combined, LogSource, ObjectId,
        commands::{COPY_PATH, FILE_SELECTED, JUMP_TO_SOURCE, KEY, SHOW_DIFF},
    },
};

/// The key of the tree: it takes the focus.
pub const REPOSITORY: &str = "git-repository-files";
const BAR: f32 = 32.;

/// The key of a row, by its place among the ones in sight.
pub fn repository_key(row: usize) -> String {
    format!("git-repository-{row}")
}

/// What is in a folder: the names, and whether each is a folder.
type Entries = Vec<(String, bool)>;
type Reading = BoxFuture<'static, Result<Entries, String>>;

/// A row in sight.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    path: String,
    depth: usize,
    is_folder: bool,
}

/// The tree without the screen: what was read of it, what is open and what is selected.
#[derive(Default)]
struct Tree {
    /// The folders that were read, by their paths; the root is the empty one.
    folders: BTreeMap<String, Entries>,
    open: HashSet<String>,
    lines: Vec<Line>,
    selected: usize,
    version: u64,
}

impl Tree {
    /// The rows again; the selection stays on its row, or goes to the folder that closed over it.
    fn lay_out(&mut self) {
        let mut lines = Vec::new();
        self.put("", 0, &mut lines);
        let mut path = self.line().map(|line| line.path.as_str());
        self.selected = loop {
            let Some(wanted) = path else {
                break 0;
            };
            if let Some(at) = lines.iter().position(|line| line.path == wanted) {
                break at;
            }
            path = wanted.rsplit_once('/').map(|(folder, _)| folder);
        };
        self.lines = lines;
        self.version += 1;
    }

    fn put(&self, folder: &str, depth: usize, lines: &mut Vec<Line>) {
        for (name, is_folder) in self.folders.get(folder).into_iter().flatten() {
            let path = match folder.is_empty() {
                true => name.clone(),
                false => format!("{folder}/{name}"),
            };
            let is_open = *is_folder && self.open.contains(&path);
            lines.push(Line {
                path: path.clone(),
                depth,
                is_folder: *is_folder,
            });
            if is_open {
                self.put(&path, depth + 1, lines);
            }
        }
    }

    fn line(&self) -> Option<&Line> {
        self.lines.get(self.selected)
    }

    fn file(&self) -> Option<&str> {
        let line = self.line()?;
        (!line.is_folder).then_some(line.path.as_str())
    }

    fn select(&mut self, row: usize) {
        self.selected = row.min(self.lines.len().saturating_sub(1));
        self.version += 1;
    }

    /// The row of the folder that the selected one is in.
    fn parent(&self) -> Option<usize> {
        let (folder, _) = self.line()?.path.rsplit_once('/')?;
        self.lines.iter().position(|line| line.path == folder)
    }
}

pub(super) struct RepositoryTab {
    source: Arc<dyn LogSource>,
    commit: ObjectId,
    /// The number of the repository of the commit: the window works with it when the files are asked for (G51).
    root: u8,
    given: RefCell<Given>,
    alarm: Arc<Alarm>,
    tree: RefCell<Tree>,
    reading: RefCell<Vec<(String, Reading)>>,
    running: RefCell<Vec<BoxFuture<'static, ()>>>,
    problem: RefCell<Option<String>>,
    copied: RefCell<Option<String>>,
    /// What waits until the tree has the focus, and the frames it waited: the conditions of the commands know it then.
    asked: RefCell<Option<(u8, Asked)>>,
    place: Rc<Place>,
}

/// What a press asks of the window.
enum Asked {
    Run(&'static str),
    Menu((f32, f32), Vec<MenuLine>),
}

/// How many frames it waits at most.
const FRAMES_TO_FOCUS: u8 = 5;

impl RepositoryTab {
    pub(super) fn new(
        source: Arc<dyn LogSource>,
        commit: ObjectId,
        given: Given,
        window: Waker,
    ) -> Rc<Self> {
        let alarm = Alarm::new();
        alarm.connect(window);
        let tab = Self {
            root: source.root(),
            source,
            commit,
            given: RefCell::new(given),
            alarm,
            tree: RefCell::default(),
            reading: RefCell::default(),
            running: RefCell::default(),
            problem: RefCell::default(),
            copied: RefCell::default(),
            asked: RefCell::default(),
            place: Rc::default(),
        };
        tab.read("");
        Rc::new(tab)
    }

    /// The commit as a person reads it.
    pub(super) fn name(&self) -> String {
        shown(&self.commit.to_string()).to_owned()
    }

    pub(super) fn is_busy(&self) -> bool {
        !self.reading.borrow().is_empty()
    }

    pub(super) fn give(&self, change: impl FnOnce(&mut Given)) {
        change(&mut self.given.borrow_mut());
    }

    fn read(&self, folder: &str) {
        let reading = self.source.files_at(self.commit, folder);
        self.reading.borrow_mut().push((folder.to_owned(), reading));
        self.alarm.ring();
    }

    /// Takes what came since the last frame; `true` when the tab is to be drawn again.
    pub(super) fn poll(&self) -> bool {
        if !self.alarm.take() {
            return false;
        }
        let mut read = Vec::new();
        self.reading.borrow_mut().retain_mut(|(folder, reading)| {
            let Some(entries) = self.alarm.look(reading.as_mut()) else {
                return true;
            };
            read.push((std::mem::take(folder), entries));
            false
        });
        self.running
            .borrow_mut()
            .retain_mut(|running| self.alarm.look(running.as_mut()).is_none());
        let is_changed = !read.is_empty();
        for (folder, entries) in read {
            match entries {
                Ok(entries) => {
                    self.tree.borrow_mut().folders.insert(folder, entries);
                }
                Err(reason) => *self.problem.borrow_mut() = Some(reason),
            }
        }
        if is_changed {
            self.tree.borrow_mut().lay_out();
        }
        is_changed || self.copied.borrow().is_some()
    }

    pub(super) fn settle(&self, tx: &mut Tx) {
        if let Some(copied) = self.copied.take() {
            tx.copy(copied);
        }
        let asked = self.asked.take();
        if let Some((waited, asked)) = asked {
            if waited < FRAMES_TO_FOCUS && !(waited > 0 && tx.focus_within(REPOSITORY)) {
                self.asked.replace(Some((waited + 1, asked)));
                self.alarm.ring();
            } else if let Some(host) = self.given.borrow().host.clone() {
                match asked {
                    Asked::Run(command) => host.run(command),
                    Asked::Menu(at, lines) => host.open_menu(at, lines),
                }
            }
        }
        self.place.settle(REPOSITORY, tx);
    }

    /// The tree has the focus, and then the rest is done.
    fn focus_and(&self, asked: Asked, tx: &mut Tx) {
        tx.focus(REPOSITORY, false);
        self.asked.replace(Some((0, asked)));
        self.alarm.ring();
    }

    pub(super) fn come_back(&self) {
        self.place.come_back();
    }

    /// Opens a folder, which is read the first time, or closes it.
    fn toggle(&self, row: usize) {
        let mut tree = self.tree.borrow_mut();
        tree.select(row);
        let Some(line) = tree.line().filter(|line| line.is_folder).cloned() else {
            return;
        };
        if !tree.open.remove(&line.path) {
            tree.open.insert(line.path.clone());
        }
        let is_read = tree.folders.contains_key(&line.path);
        tree.lay_out();
        drop(tree);
        let is_asked = {
            let reading = self.reading.borrow();
            reading.iter().any(|(folder, _)| *folder == line.path)
        };
        if !is_read && !is_asked {
            self.read(&line.path);
        }
    }

    /// Enter and two clicks: a file as it was then, a folder opens or closes.
    fn activate(&self) {
        let row = self.tree.borrow().selected;
        let has_file = self.tree.borrow().file().is_some();
        match has_file {
            true => self.run_on_file(file::OPEN_REVISION),
            false => self.toggle(row),
        }
    }

    fn run_on_file(&self, command: &str) {
        let Some(path) = self.tree.borrow().file().map(str::to_owned) else {
            return;
        };
        // Of the whole tree a file is there in the commit: what the commit did to it does not matter.
        let file = ChangedFile {
            kind: ChangeKind::Modified,
            path,
            old_path: None,
        };
        let combined = Combined::of_one(self.commit, file, None);
        let running = self.source.run_on_file(command, &combined);
        self.running.borrow_mut().push(running);
        self.alarm.ring();
    }

    pub(super) fn run(&self, command: &str) -> Result<(), ApiError> {
        match command {
            SHOW_DIFF => self.run_on_file(file::COMPARE_WITH_LOCAL),
            JUMP_TO_SOURCE => {
                if let Some(path) = self.tree.borrow().file() {
                    self.source.jump_to_source(self.root, path);
                }
            }
            COPY_PATH => {
                let path = self.tree.borrow().file().map(str::to_owned);
                *self.copied.borrow_mut() =
                    path.and_then(|path| self.source.absolute_path(self.root, &path));
                self.alarm.ring();
            }
            command if file::OF_A_FILE.contains(&command) => self.run_on_file(command),
            _ => return Err(not_open(command)),
        }
        Ok(())
    }

    fn on_key(&self, event: &KeyEvent) -> bool {
        let mods = event.mods;
        if mods.cmd || mods.ctrl || mods.alt || mods.shift {
            return false;
        }
        let (row, last) = {
            let tree = self.tree.borrow();
            (tree.selected, tree.lines.len().saturating_sub(1))
        };
        let page = self.place.page();
        let to = match &event.key {
            Key::Up => row.saturating_sub(1),
            Key::Down => row + 1,
            Key::PageUp => row.saturating_add_signed(-page),
            Key::PageDown => row.saturating_add_signed(page),
            Key::Home => 0,
            Key::End => last,
            Key::Enter => {
                self.activate();
                return true;
            }
            Key::Right | Key::Left => {
                let (is_open, is_folder, parent) = {
                    let tree = self.tree.borrow();
                    let line = tree.line();
                    let is_open = line.is_some_and(|line| tree.open.contains(&line.path));
                    let is_folder = line.is_some_and(|line| line.is_folder);
                    (is_open, is_folder, tree.parent())
                };
                match (event.key == Key::Right, is_open) {
                    (true, false) if is_folder => {
                        self.toggle(row);
                        return true;
                    }
                    (true, true) => row + 1,
                    (false, true) => {
                        self.toggle(row);
                        return true;
                    }
                    (true, false) => return true,
                    (false, false) => parent.unwrap_or(row),
                }
            }
            _ => return false,
        };
        self.tree.borrow_mut().select(to);
        self.place.show(to.min(last));
        true
    }

    fn menu(&self) -> Vec<MenuLine> {
        if self.tree.borrow().file().is_none() {
            return Vec::new();
        }
        let given = self.given.borrow();
        let item = |command: &str, title: &str| MenuLine::Item {
            command: command.to_owned(),
            title: given.text(title),
            available: true,
        };
        vec![
            item(file::OPEN_REVISION, "log.menu.open-revision"),
            item(file::COMPARE_WITH_LOCAL, "log.menu.compare-with-local"),
            item(JUMP_TO_SOURCE, "log.menu.jump-to-source"),
            MenuLine::Separator,
            item(file::GET, "log.menu.get"),
            MenuLine::Separator,
            item(file::HISTORY, "log.menu.history"),
            item(COPY_PATH, "log.menu.copy-path"),
        ]
    }

    pub(super) fn view(self: &Rc<Self>, look: &Look) -> El {
        let given = self.given.borrow().clone();
        col()
            .key("git-repository")
            .key_context(KEY)
            .w_full()
            .h_full()
            .min_h(0.)
            .fill(look.editor_card())
            .font(TextStyle::new(UI_TEXT_SIZE, 400.))
            .color(look.text())
            .child(self.bar(&given, look))
            .child(self.files(&given, look))
    }

    fn bar(self: &Rc<Self>, given: &Given, look: &Look) -> El {
        let words = Message::new("history.repository.at").with("commit", self.name());
        let title = given.text("commands.history-close");
        let close = Tool {
            key: CLOSE,
            command: CLOSE,
            title: &title,
            picture: Picture::Icon(Icon::Action(ActionIcon::Close)),
            enabled: true,
            on: None,
        };
        let tab = self.clone();
        let press = TxHandler::any(move |tx: &mut Tx| tab.focus_and(Asked::Run(CLOSE), tx));
        row()
            .role("toolbar")
            .label(given.text("history.repository.bar"))
            .w_full()
            .h(bar_height(look, BAR))
            .shrink_by(0.)
            .px(8.)
            .center_y()
            .border_sides([0., 0., 1., 0.], look.border())
            .child(small(given.message(&words), look.text()))
            .child(el().grow(1.))
            .child(close.draw(given, look, press))
    }

    fn files(self: &Rc<Self>, given: &Given, look: &Look) -> El {
        let tree = self.tree.borrow();
        let list = List {
            key: REPOSITORY,
            role: "tree",
            label: given.text("history.repository.bar"),
            contexts: match tree.file() {
                Some(_) => vec![FILE_SELECTED],
                None => Vec::new(),
            },
            place: &self.place,
            look,
        };
        let keys = self.clone();
        let on_key = move |event: &KeyEvent, _tx: &mut Tx| keys.on_key(event);
        let problem = self.problem.borrow().clone();
        if let Some(reason) = problem {
            let words = Message::new("log.commit-failed").with("reason", reason);
            let words = text(given.message(&words)).role("alert").wrap();
            return list.around(words.padding(16.), on_key);
        }
        if tree.folders.is_empty() {
            let words = text(given.text("log.loading-commit")).role("status");
            return list.around(words.color(look.muted()).padding(16.), on_key);
        }
        let (rows, row_given, row_look) = (self.clone(), given.clone(), look.clone());
        let version = (tree.version, look.id.clone(), look.dark);
        let list = list.draw(
            tree.lines.len(),
            repository_key,
            move |index, focused| rows.row(index, focused, &row_given, &row_look),
            version,
            on_key,
        );
        given.scroll_bar(list, false, look)
    }

    fn row(self: &Rc<Self>, index: usize, focused: bool, given: &Given, look: &Look) -> El {
        let tree = self.tree.borrow();
        let Some(line) = tree.lines.get(index) else {
            return row();
        };
        let name = line.path.rsplit('/').next().unwrap_or(&line.path);
        let toggle = self.clone();
        let arrow = line.is_folder.then(|| Arrow {
            key: format!("{}-arrow", repository_key(index)),
            expanded: tree.open.contains(&line.path),
            press: TxHandler::any(move |tx: &mut Tx| {
                toggle.toggle(index);
                tx.focus(REPOSITORY, false);
            }),
        });
        let drawn = Row {
            depth: line.depth,
            spoken: name.to_owned(),
            label: name.to_owned(),
            color: look.text(),
            icon: Some(match line.is_folder {
                true => Icon::Directory,
                false => Icon::File(line.path.clone()),
            }),
            arrow,
            selected: tree.selected == index,
            ..Row::default()
        };
        let (press, menu) = (self.clone(), self.clone());
        drawn
            .draw(given, look, focused)
            .on_press(TxHandler::any(move |tx: &mut Tx| {
                press.tree.borrow_mut().select(index);
                tx.focus(REPOSITORY, false);
                if tx.press_clicks() == 2 {
                    press.activate();
                }
            }))
            .on_secondary_press_local_handler(PointerHandler::any(move |press, tx: &mut Tx| {
                menu.tree.borrow_mut().select(index);
                let at = press.window();
                match menu.menu() {
                    lines if lines.is_empty() => tx.focus(REPOSITORY, false),
                    lines => menu.focus_and(Asked::Menu((at.x, at.y), lines), tx),
                }
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries(names: &[&str]) -> Entries {
        let names = names.iter();
        names
            .map(|name| match name.strip_suffix('/') {
                Some(folder) => (folder.to_owned(), true),
                None => ((*name).to_owned(), false),
            })
            .collect()
    }

    /// G43, GT-88: the rows are the folders that are open with what is in them; a folder that closes takes the selection
    /// of what was in it, and one that was open under it is open again with it.
    #[test]
    fn g43_gt88_the_rows_of_the_tree() {
        let mut tree = Tree::default();
        tree.folders
            .insert(String::new(), entries(&["docs/", "src/", "a.ts"]));
        tree.lay_out();
        let rows = |tree: &Tree| {
            let rows = tree.lines.iter();
            let rows = rows.map(|line| format!("{}{}", "  ".repeat(line.depth), line.path));
            rows.collect::<Vec<_>>()
        };
        assert_eq!(rows(&tree), ["docs", "src", "a.ts"]);
        assert_eq!((tree.file(), tree.parent()), (None, None));
        tree.select(2);
        assert_eq!(tree.file(), Some("a.ts"));
        for (folder, inside) in [("src", &["in/", "b.ts"][..]), ("src/in", &["c.ts"])] {
            tree.folders.insert(folder.into(), entries(inside));
            tree.open.insert(folder.into());
        }
        tree.lay_out();
        let all = [
            "docs",
            "src",
            "  src/in",
            "    src/in/c.ts",
            "  src/b.ts",
            "a.ts",
        ];
        assert_eq!(rows(&tree), all);
        assert_eq!(tree.selected, 5, "the same file");
        tree.select(3);
        assert_eq!(tree.parent(), Some(2));
        tree.select(99);
        assert_eq!(tree.selected, 5);
        tree.select(3);
        tree.open.remove("src");
        tree.lay_out();
        assert_eq!(rows(&tree), ["docs", "src", "a.ts"]);
        assert_eq!(tree.selected, 1, "the folder that closed");
        tree.open.insert("src".into());
        tree.lay_out();
        assert_eq!(rows(&tree), all);
    }
}
