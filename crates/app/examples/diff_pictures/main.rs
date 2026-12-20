//! The tab of a difference with the bar and the headers of the reference in the real window (UI-28,
//! docs/decisions/0154): pictures from the frames of the renderer, without the screen. The application starts as
//! `webcyclone_app::start` puts a project together, without activating itself; a frame is drawn on purpose before each
//! picture. The names and the texts are made up.
//!
//!   cargo run -p webcyclone-app --example diff_pictures -- <light|dark> <config> <project> <pictures>
//!
//! Makes a repository with three changed files and one that git does not track, then
//! `<pictures>/diff-split-<theme>.png` (Show Diff with Working Tree of `main`: a list of files, side by side, the
//! unchanged lines folded) and, in the dark theme, `diff-unified-dark.png` (the same in one column) and
//! `diff-commit-dark.png` (the difference of a file of the window Commit: the flags of the groups, one of them out, the
//! flag of the whole file partly checked, the count of the included differences).

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::{AnyWindowHandle, App, AppContext as _, AsyncApp, Entity, test::TestWindowExt as _};
use webcyclone_app::{Application, Startup, start};
use webcyclone_builtin_git::{
    branch_actions::DIFF_FILE,
    diff::commands::{NEXT_DIFFERENCE, TOGGLE_DIFF_LAYOUT},
    views::DiffView,
};
use webcyclone_core::{
    Paths,
    api::commands::{Argument, Commands as _},
};

const BOOKS: &str = "src/catalog/books.ts";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: diff_pictures <light|dark> <config> <project> <pictures>";
    let arg = |index: usize| {
        args.get(index)
            .cloned()
            .unwrap_or_else(|| panic!("{usage}"))
    };
    let (theme, config, project, out) = (
        arg(0),
        PathBuf::from(arg(1)),
        PathBuf::from(arg(2)),
        PathBuf::from(arg(3)),
    );
    std::fs::create_dir_all(&config).expect("the configuration");
    std::fs::create_dir_all(&out).expect("the directory of the pictures");
    make_the_repository(&project);
    let settings = format!(
        "[ui]\ntheme = \"themes.{theme}\"\n[editor]\nautosave = false\ninheritance-marks = false\n"
    );
    std::fs::write(Paths::new(&config).settings(), settings).expect("the settings");
    webcyclone_app::gpui_application().run(move |cx| {
        let startup = Startup {
            paths: Ok(Paths::new(&config)),
            ..Startup::new(project.clone())
        };
        let app = start(startup, App::quit, cx).expect("the project opens");
        cx.spawn(async move |cx| {
            // The plugin finds the repository on a thread of its own.
            pause(cx, 800).await;
            pictures(&app, &theme, &out, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// `git` with a configuration of its own, not of the user, and fixed names and dates.
fn git(directory: &Path, arguments: &[&str]) -> String {
    let date = "@1764000000 +0300";
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("HOME", directory)
        .env("GIT_AUTHOR_NAME", "Ирина Соколова")
        .env("GIT_AUTHOR_EMAIL", "team@example.org")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_NAME", "Ирина Соколова")
        .env("GIT_COMMITTER_EMAIL", "team@example.org")
        .env("GIT_COMMITTER_DATE", date)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git is installed");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

fn write(project: &Path, file: &str, text: &str) {
    let path = project.join(file);
    std::fs::create_dir_all(path.parent().unwrap()).expect("the directory");
    std::fs::write(path, text).expect("the file");
}

/// The catalog of a shop of books, before and after.
fn books(after: bool) -> String {
    let mut text =
        String::from("import { Book } from \"./book\";\n\nexport const books: Book[] = [\n");
    let titles = [
        ("Пушкин", "Евгений Онегин", 1833),
        ("Гоголь", "Мёртвые души", 1842),
        ("Толстой", "Война и мир", 1869),
        ("Достоевский", "Идиот", 1869),
        ("Чехов", "Вишнёвый сад", 1904),
        ("Булгаков", "Мастер и Маргарита", 1967),
        ("Ильф и Петров", "Двенадцать стульев", 1928),
        ("Пастернак", "Доктор Живаго", 1957),
    ];
    for (author, title, year) in titles {
        if after && author == "Гоголь" {
            continue;
        }
        text.push_str(&format!(
            "  {{ author: \"{author}\", title: \"{title}\", year: {year} }},\n"
        ));
    }
    if after {
        text.push_str(
            "  { author: \"Лермонтов\", title: \"Герой нашего времени\", year: 1840 },\n",
        );
    }
    text.push_str("];\n\n");
    let finder = match after {
        false => {
            "export function byAuthor(author: string): Book[] {\n  return books.filter((book) => book.author === author);\n}\n"
        }
        true => {
            "export function byAuthor(author: string): Book[] {\n  const wanted = author.trim().toLowerCase();\n  return books.filter((book) => book.author.toLowerCase() === wanted);\n}\n"
        }
    };
    text.push_str(finder);
    text.push_str("\nexport function byYear(year: number): Book[] {\n  return books.filter((book) => book.year === year);\n}\n");
    text
}

fn make_the_repository(project: &Path) {
    if project.join(".git").exists() {
        return;
    }
    std::fs::create_dir_all(project).expect("the project");
    git(project, &["init", "-q", "--template=", "-b", "main"]);
    write(project, "README.md", "# Книжная лавка\n");
    write(project, BOOKS, &books(false));
    write(
        project,
        "src/cart.ts",
        "export const cart: string[] = [];\n\nexport function add(title: string) {\n  cart.push(title);\n}\n",
    );
    write(
        project,
        "src/price.ts",
        "export const currency = \"RUB\";\nexport const discount = 0;\n",
    );
    git(project, &["add", "."]);
    git(project, &["commit", "-q", "-m", "Каталог"]);
    write(project, BOOKS, &books(true));
    write(
        project,
        "src/cart.ts",
        "export const cart: string[] = [];\n\nexport function add(title: string) {\n  if (!cart.includes(title)) {\n    cart.push(title);\n  }\n}\n",
    );
    write(
        project,
        "src/price.ts",
        "export const currency = \"RUB\";\nexport const discount = 0.1;\n",
    );
    write(project, "notes.md", "Позвонить поставщику.\n");
}

async fn pause(cx: &mut AsyncApp, millis: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(millis))
        .await;
}

fn run(app: &Application, command: &str, arguments: Vec<Argument>) {
    app.runner
        .execute(command.into(), arguments)
        .unwrap_or_else(|error| panic!("{command}: {error}"));
}

fn draw(window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.draw(cx).clear(cx);
        })
    });
}

/// The tab of a difference of `path` — of a commit or not — once it has compared its sides.
async fn compared(
    app: &Application,
    path: &str,
    for_commit: bool,
    cx: &mut AsyncApp,
) -> Entity<DiffView> {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let view = cx.update(|cx| {
            cx.update_window(app.window, |_, window, cx| {
                let tabs = webcyclone_ui::native_views::tabs(window, cx).into_iter();
                let mut views =
                    tabs.filter_map(|tab| tab.read(cx).view().view().clone().downcast().ok());
                views.find(|view: &Entity<DiffView>| {
                    let view = view.read(cx);
                    view.key().path == path
                        && view.key().for_commit == for_commit
                        && view.compared().is_some()
                        && view.files().is_some()
                })
            })
        });
        if let Ok(Some(view)) = view {
            return view;
        }
        assert!(Instant::now() < deadline, "the difference of {path}");
        draw(app.window, cx);
        pause(cx, 20).await;
    }
}

async fn pictures(app: &Application, theme: &str, out: &Path, cx: &mut AsyncApp) {
    let window = app.window;
    // Show Diff with Working Tree of `main`, as the tree of the branches opens it: a list of the files that differ.
    cx.update(|_| {
        run(
            app,
            DIFF_FILE,
            vec![
                Argument::new("branch", "main"),
                Argument::new("path", BOOKS),
            ],
        )
    });
    compared(app, BOOKS, false, cx).await;
    // The second difference is the current one.
    for _ in 0..2 {
        cx.update(|_| run(app, NEXT_DIFFERENCE, Vec::new()));
    }
    pause(cx, 300).await;
    picture(&out.join(format!("diff-split-{theme}.png")), window, cx).await;
    if theme != "dark" {
        return;
    }
    cx.update(|_| run(app, TOGGLE_DIFF_LAYOUT, Vec::new()));
    pause(cx, 300).await;
    picture(&out.join("diff-unified-dark.png"), window, cx).await;
    cx.update(|_| run(app, TOGGLE_DIFF_LAYOUT, Vec::new()));

    // The window Commit and the difference of its first file with the flags; the second group left out.
    cx.update(|_| run(app, "git.toggle-commit-window", Vec::new()));
    pause(cx, 800).await;
    cx.update(|_| run(app, "git.show-commit-diff", Vec::new()));
    let diff = compared(app, BOOKS, true, cx).await;
    let deadline = Instant::now() + Duration::from_secs(30);
    while cx.update(|cx| {
        diff.read(cx)
            .chosen_groups()
            .is_none_or(|chosen| chosen.len() < 2)
    }) {
        assert!(Instant::now() < deadline, "the groups of the commit");
        pause(cx, 20).await;
    }
    draw(window, cx);
    let _ = cx.update(|cx| {
        cx.update_window(window, |_, window, cx| {
            window.click(("diff-choose", 1usize), cx);
        })
    });
    cx.update(|_| run(app, NEXT_DIFFERENCE, Vec::new()));
    pause(cx, 500).await;
    picture(&out.join("diff-commit-dark.png"), window, cx).await;
}

/// The frame of the renderer: no screen is needed.
async fn picture(file: &Path, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let _ = std::fs::remove_file(file);
    // The view of gpui-kit measures its width in the first frame and lays the columns out in the next ones.
    for _ in 0..4 {
        draw(window, cx);
        pause(cx, 100).await;
    }
    let frame = cx.update(|cx| cx.update_window(window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {}", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}
