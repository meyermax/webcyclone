//! N35: a query of several lines, what of a text counts, and where the search looks: a package, a directory without the
//! ones below it, a set of files, the libraries.

use std::time::Instant;

use webcyclone_core::{
    SettingsLayer,
    api::{
        values::Value,
        vcs::{FileState, FileStatus},
    },
};
use webcyclone_ui::{
    editor::{find::history::row_key, language::windows::FIND_WINDOW},
    find_in_files::{
        DIRECTORY_FIELD, FILE_SET, FILTER, IN_DIRECTORY, IN_FILE_SET, IN_MODULE, IN_PROJECT,
        MASK_FIELD, MASK_ON, NEW_LINE, QUERY, SUBDIRECTORIES,
        within::{Context, FileSet},
    },
    testing::{WAIT, open_file, press_keys, select, settle, type_text, wait_until},
};

use super::{NEEDLES, Window, searching, window, window_of};

const GUIDE: &str = "docs/guide.md";
const MAIN: &str = "src/main.ts";
const SHOP: &str = "packages/shop/src/shop.ts";

/// The project with a package, tests, and a library.
fn window_with_a_package() -> Window {
    let project = super::project()
        .file(".gitignore", "build/\nnode_modules/\n")
        .file("packages/shop/package.json", "{}\n")
        .file(SHOP, "// needle of the shop\n")
        .file("packages/shop/src/shop.spec.ts", "// needle of its test\n")
        .file("src/__tests__/main.ts", "// needle of a test\n")
        .file("node_modules/lib/index.js", "// needle of a library\n")
        .file("node_modules/lib/deep/more.js", "// needle in it\n")
        .file(
            "packages/shop/node_modules/own/index.js",
            "// needle of its own\n",
        );
    window_of(project)
}

impl Window {
    /// Chooses a row of the list that a button opens.
    fn choose_row(&mut self, button: &str, row: usize) {
        self.click(button);
        self.click(&row_key(row));
    }

    fn look_at(&mut self, context: Context) {
        let row = Context::ALL.iter().position(|it| *it == context).unwrap();
        self.choose_row(FILTER, row);
        assert_eq!(self.dialog().context, context);
    }

    fn look_among(&mut self, files: FileSet) {
        let row = FileSet::ALL.iter().position(|it| *it == files).unwrap();
        self.choose_row(FILE_SET, row);
        assert_eq!(self.dialog().file_set, files);
    }

    /// The files of the lines, in their order, each once.
    fn files(&self) -> Vec<String> {
        let lines = self.lines().into_iter();
        let mut files: Vec<String> = lines
            .map(|line| line.split(':').next().unwrap().to_owned())
            .collect();
        files.dedup();
        files
    }

    /// Lines of a setting, as a person writes them.
    fn set(&mut self, key: &str, lines: &[&str]) {
        let project = self.rt.state.project.as_ref().expect("the project");
        let lines = lines.iter().map(|line| (*line).to_owned()).collect();
        let layer = SettingsLayer::User;
        let set = project.settings.set(layer, key, Value::Texts(lines));
        set.expect("the setting is known").detach();
        settle(&mut self.rt, 2);
    }

    /// Looks for the needle until it is in these files only: the list of the files is made anew in the background.
    fn until_files(&mut self, expected: &[&str]) {
        let deadline = Instant::now() + WAIT;
        loop {
            for query in ["nothing has this", "needle"] {
                self.click(QUERY);
                press_keys(&mut self.rt, "cmd-a");
                self.write(query);
            }
            let mut files = self.files();
            files.sort_unstable();
            if files == expected {
                return;
            }
            assert!(Instant::now() < deadline, "{files:?}");
        }
    }

    fn look_in(&mut self, directory: &str) {
        self.click(DIRECTORY_FIELD);
        press_keys(&mut self.rt, "cmd-a");
        self.write(directory);
    }
}

/// N35: ⇧⌘↩ and the button put a new line into the query, whose field grows; the arrows go through its lines before the
/// list; the selection of the editor may have several lines, and so may the clipboard.
#[test]
fn n35_a_query_has_several_lines() {
    let mut window = searching("guide.");
    let height = window.rect(QUERY)[3];
    press_keys(&mut window.rt, "cmd-right cmd-shift-enter");
    type_text(&mut window.rt, "needle");
    window.ended();
    assert_eq!(window.dialog().query.text, "guide.\nneedle");
    assert_eq!(window.lines(), NEEDLES[..1]);
    assert_eq!(window.dialog().preview().marked(), ["guide.\nneedle"]);
    settle(&mut window.rt, 30);
    assert!(window.rect(QUERY)[3] > height, "both lines are seen");

    press_keys(&mut window.rt, "up");
    let edit = &window.dialog().query;
    assert!(edit.focus <= "guide.".len(), "{}", edit.focus);
    window.click(NEW_LINE);
    assert_eq!(window.dialog().query.text.matches('\n').count(), 2);
    window.press("escape");

    open_file(&mut window.rt, GUIDE);
    let text = window.rt.state.editor.front().unwrap().edit.text.clone();
    let start = text.find("the guide").unwrap();
    select(&mut window.rt, start..text.len() - 1);
    window.open();
    assert_eq!(window.dialog().query.text, "the guide.\nneedle again");
    assert_eq!(window.lines(), NEEDLES[..1]);

    let clipboard = rune::clipboard::memory();
    window.rt.use_clipboard(&clipboard);
    clipboard.set_text("guide.\r\nneedle again");
    press_keys(&mut window.rt, "cmd-a cmd-v");
    settle(&mut window.rt, 2);
    window.ended();
    assert_eq!(window.dialog().query.text, "guide.\nneedle again");
}

/// N35: only the comments, only the strings, or everything else; the tool window Find has the same lines, also when they
/// are looked for again.
#[test]
fn n35_comments_strings_and_the_rest() {
    let mut window = searching("needle");
    assert_eq!(window.lines(), NEEDLES);
    window.look_at(Context::InComments);
    let error = window.dialog().live().shown().error.clone();
    assert_eq!(window.lines(), NEEDLES[4..], "{error:?}");
    window.look_at(Context::InStrings);
    assert_eq!(window.lines(), NEEDLES[2..4]);
    window.look_at(Context::ExceptStrings);
    assert_eq!(
        window.lines(),
        [NEEDLES[0], NEEDLES[1], NEEDLES[4]],
        "in the order of the files"
    );
    window.look_at(Context::ExceptBoth);
    assert_eq!(window.lines(), NEEDLES[..2]);

    // The keys of the list.
    window.click(FILTER);
    window.press("up enter");
    assert_eq!(window.dialog().context, Context::ExceptStrings);
    window.look_at(Context::InComments);
    window.press("cmd-enter");
    let rows = ["1 match of “needle” in 1 file", MAIN, "menu(); // needle"];
    wait_until(&mut window.rt, "the line", |s| {
        let shown = s.tool_windows.rows(FIND_WINDOW);
        shown.iter().map(|row| row.trim()).eq(rows)
    });
    press_keys(&mut window.rt, "cmd-r");
    settle(&mut window.rt, 5);
    wait_until(&mut window.rt, "the line again", |s| {
        let shown = s.tool_windows.rows(FIND_WINDOW);
        shown.iter().map(|row| row.trim()).eq(rows)
    });
}

/// N35: the open files, the current one, the tests and the rest; the masks hold in them too.
#[test]
fn n35_a_set_of_files() {
    let mut window = window_with_a_package();
    open_file(&mut window.rt, GUIDE);
    open_file(&mut window.rt, MAIN);
    window.open();
    window.write("needle");
    window.click(IN_FILE_SET);
    window.look_among(FileSet::Open);
    assert_eq!(window.files(), [GUIDE, MAIN]);
    window.look_among(FileSet::Current);
    assert_eq!(window.files(), [MAIN]);
    window.look_among(FileSet::Tests);
    let tests = ["packages/shop/src/shop.spec.ts", "src/__tests__/main.ts"];
    assert_eq!(window.files(), tests);
    window.look_among(FileSet::Production);
    let own = [
        GUIDE,
        SHOP,
        "src/components/MainMenu.tsx",
        "src/long.ts",
        MAIN,
    ];
    assert_eq!(window.files(), own);

    window.look_among(FileSet::Open);
    window.click(MASK_ON);
    window.click(MASK_FIELD);
    type_text(&mut window.rt, "*.md");
    window.ended();
    assert_eq!(window.files(), [GUIDE]);
    window.look_among(FileSet::Current);
    assert_eq!(window.files(), [""; 0]);
    assert_eq!(window.status(), "Nothing found");
    window.click(MASK_FIELD);
    press_keys(&mut window.rt, "cmd-a");
    type_text(&mut window.rt, "!*.md");
    window.ended();
    window.look_among(FileSet::Open);
    assert_eq!(window.files(), [MAIN]);
}

/// The scopes of the project, as they are written for everybody.
const SCOPES: &str = "\
[[scope]]
name = \"Source\"
files = [\"src/\", \"packages/\", \"!*.spec.ts\", \"!__tests__/\"]

[[scope]]
name = \"All but the code\"
files = [\"!*.ts\", \"!*.tsx\"]
";

/// U50, NV-187: a scope is chosen after the sets of the program, by the mouse and by the keys; the masks hold in it too;
/// the next window has it. A scope that is no more has no files.
#[test]
fn u50_nv187_a_scope_is_searched() {
    let project = super::project()
        .file(".webcyclone/scopes.toml", SCOPES)
        .file("packages/shop/src/shop.ts", "// needle of the shop\n")
        .file("packages/shop/src/shop.spec.ts", "// needle of its test\n")
        .file("src/__tests__/main.ts", "// needle of a test\n");
    let mut window = window_of(project);
    wait_until(&mut window.rt, "the scopes", |s| {
        s.editor.parts.scopes.all().len() == 2
    });
    window.open();
    window.write("needle");
    window.click(IN_FILE_SET);
    let first = FileSet::ALL.len();
    window.choose_row(FILE_SET, first);
    window.ended();
    assert_eq!(window.dialog().file_set, FileSet::Named);
    assert_eq!(window.dialog().named.as_deref(), Some("Source"));
    assert_eq!(window.says(FILE_SET).as_deref(), Some("Source"));
    let source = [SHOP, "src/components/MainMenu.tsx", "src/long.ts", MAIN];
    assert_eq!(window.files(), source);
    // Down from the scope that is chosen.
    window.click(FILE_SET);
    window.press("down enter");
    window.ended();
    assert_eq!(window.dialog().named.as_deref(), Some("All but the code"));
    assert_eq!(window.files(), [GUIDE]);

    window.choose_row(FILE_SET, first);
    window.click(MASK_ON);
    window.click(MASK_FIELD);
    type_text(&mut window.rt, "*.tsx");
    window.ended();
    assert_eq!(window.files(), ["src/components/MainMenu.tsx"]);
    window.click(MASK_ON);
    window.ended();
    assert_eq!(window.files(), source);

    // The lines of the tool window Find are of the scope too.
    window.press("cmd-enter");
    wait_until(&mut window.rt, "the lines", |s| {
        let rows = s.tool_windows.rows(FIND_WINDOW);
        rows.first().is_some_and(|row| row.contains("in 4 files"))
    });

    let scopes = window.project.root().join(".webcyclone/scopes.toml");
    std::fs::remove_file(scopes).unwrap();
    wait_until(&mut window.rt, "no scopes", |s| {
        s.editor.parts.scopes.all().is_empty()
    });
    window.open();
    window.write("needle");
    assert_eq!(window.dialog().file_set, FileSet::Named);
    assert_eq!(window.files(), [""; 0]);
    window.look_among(FileSet::Production);
    assert_eq!(window.dialog().named, None);
    assert!(!window.files().is_empty());
}

/// N35: the files that git says are changed or new, also the ones in a new directory.
#[test]
fn n35_the_changed_files() {
    let mut window = window_with_a_package();
    window.open();
    window.write("needle");
    let project = window.rt.state.project.as_ref().unwrap();
    let vcs = &project.services.vcs;
    let provider = vcs.provider().expect("the plugin of git").id;
    let status = |path: &str, state| FileStatus {
        path: path.into(),
        state,
    };
    let statuses = vec![
        status(GUIDE, FileState::Modified),
        status("packages", FileState::Untracked),
        status("build", FileState::Ignored),
        status("src/gone.ts", FileState::Deleted),
    ];
    // Without a changed file it is nothing, not everything.
    vcs.set_statuses(&provider, Vec::new()).unwrap();
    window.click(IN_FILE_SET);
    window.look_among(FileSet::Changed);
    assert_eq!(window.files(), [""; 0]);
    window.look_among(FileSet::Open);
    let vcs = &window.rt.state.project.as_ref().unwrap().services.vcs;
    vcs.set_statuses(&provider, statuses).unwrap();
    window.look_among(FileSet::Changed);
    assert_eq!(
        window.files(),
        [GUIDE, "packages/shop/src/shop.spec.ts", SHOP]
    );
}

/// N35: the module is the package of the file in front; a file of no package is of the whole project.
#[test]
fn n35_the_package_of_the_file_in_front() {
    let mut window = window_with_a_package();
    open_file(&mut window.rt, SHOP);
    window.open();
    window.write("needle");
    window.click(IN_MODULE);
    let shop = ["packages/shop/src/shop.spec.ts", SHOP];
    assert_eq!(window.files(), shop);
    window.press("escape");
    open_file(&mut window.rt, MAIN);
    window.open();
    window.write("needle");
    assert_eq!(window.files().len(), 7);
    window.click(IN_PROJECT);
    assert_eq!(window.files().len(), 7);
}

/// N35: a directory without the ones below it; one that the rules of the project leave out is looked at when it is
/// named, a library too; the libraries of all the packages are a scope.
#[test]
fn n35_directories_and_libraries() {
    let mut window = window_with_a_package();
    window.open();
    window.write("needle");
    window.click(IN_DIRECTORY);
    window.look_in("src");
    assert_eq!(window.files().len(), 4);
    window.click(SUBDIRECTORIES);
    assert_eq!(window.files(), ["src/long.ts", MAIN]);
    window.look_in("build");
    assert_eq!(window.files(), ["build/main.js"]);
    window.look_in("node_modules/lib");
    assert_eq!(window.files(), ["node_modules/lib/index.js"]);
    window.click(SUBDIRECTORIES);
    let library = ["node_modules/lib/deep/more.js", "node_modules/lib/index.js"];
    let mut found = window.files();
    found.sort();
    assert_eq!(found, library);

    window.click(IN_FILE_SET);
    window.look_among(FileSet::Everything);
    let mut files = window.files();
    assert_eq!(files.len(), 10, "{files:?}");
    let mut libraries = files.split_off(7);
    libraries.sort();
    let own = "packages/shop/node_modules/own/index.js";
    assert_eq!(libraries, [library[0], library[1], own]);
    assert!(!files.iter().any(|file| file.contains("node_modules")));
}

/// U36: what the person excludes is not looked through, be it a directory or a mask, until it is taken back. The files of a
/// directory that is marked as one of tests are tests whatever they are called.
#[test]
fn u36_excluded_directories_are_not_searched_and_marked_ones_have_tests() {
    let mut window = window_with_a_package();
    window.open();
    let (menu, long) = ("src/components/MainMenu.tsx", "src/long.ts");
    let test = "src/__tests__/main.ts";
    window.set("search.excluded", &["/packages/", "*.md"]);
    window.until_files(&[test, menu, long, MAIN]);
    window.set("search.excluded", &[]);
    let spec = "packages/shop/src/shop.spec.ts";
    window.until_files(&[GUIDE, spec, SHOP, test, menu, long, MAIN]);

    window.set("editor.test-directories", &["src/components"]);
    window.click(IN_FILE_SET);
    window.look_among(FileSet::Tests);
    window.until_files(&[spec, test, menu]);
    window.look_among(FileSet::Production);
    window.until_files(&[GUIDE, SHOP, long, MAIN]);
}

/// L14, UI-170: what the tree of the project does not show is not found either, once somebody looks again.
#[test]
fn l14_ui170_what_is_ignored_is_not_found() {
    let mut window = window_with_a_package();
    window.open();
    let (menu, long) = ("src/components/MainMenu.tsx", "src/long.ts");
    let test = "src/__tests__/main.ts";
    window.set("project-tree.ignored", &[".git", "packages", "*.md"]);
    window.until_files(&[test, menu, long, MAIN]);
}

/// N35: the scope and the filter of a tab of the tool window Find are in the window again from its settings.
#[test]
fn n35_the_settings_of_a_tab_have_the_scope() {
    let mut window = window();
    window.open();
    window.write("needle");
    window.click(IN_FILE_SET);
    window.look_among(FileSet::Tests);
    window.look_at(Context::InComments);
    let asked = window.dialog().asked();
    window.press("cmd-enter");
    window.until_summary("“needle”");
    window.click(&webcyclone_ui::tool_windows::rows_key(FIND_WINDOW));
    window.open();
    window.look_at(Context::Anywhere);
    window.click(IN_PROJECT);
    window.press("escape");
    window.execute(webcyclone_ui::find_window::SETTINGS, Vec::new());
    wait_until(&mut window.rt, "the window", |s| s.find_in_files.is_open);
    window.ended();
    assert_eq!(window.dialog().asked(), asked);
}
