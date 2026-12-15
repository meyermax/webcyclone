//! A picture of the main window in a theme (UI-5, UI-12, docs/decisions/0139): a file of TypeScript open in the
//! editor, the project tree with files in every state of git, and the terminal below with the sixteen colors
//! of programs. The application starts as `webcyclone_app::start` puts a project together, without activating
//! itself: the window does not take the focus and is not brought to the front, its frames are drawn on
//! purpose, the picture is the frame of the renderer (`Window::render_to_image`).
//!
//!   cargo build -p webcyclone-app --example theme_pictures
//!   env HOME=<work>/home ZDOTDIR=<work>/home target/debug/examples/theme_pictures <work> <light|dark> <file.png> [<toml>]
//!
//! With `THEME_PICTURES_SOURCE` set to a file, the editor shows that file as `main.ts` instead of the code here, such
//! as the cases of the rules of highlighting of UI-12 (`docs/plans/stage-6a/report-grammar.md`). With
//! `THEME_PICTURES_REVEAL` set to a path of the project, such as `dist/main.js`, that file is opened last and selected
//! in the tree: a row outside of the project with its plate (UI-18, UI-19, `docs/plans/stage-6a/report-icons.md`).
//!
//! `<work>` is an empty directory: the project, the configuration of the application (its `settings.toml`
//! chooses the theme, and `<toml>` goes after that line, such as the font of the code of UI-15:
//! `[editor]\nfont-family = "Menlo"`) and the home of `git` and of the shell go there. Run it with that home, as above: the
//! shell of the terminal and the `git` of the plugin read nothing of the user then. The repository of the
//! project is made by the system `git` with a configuration of its own, fixed names and dates.

use std::{
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, Instant},
};

use gpui_kit::{AppContext as _, AsyncApp, Entity};
use webcyclone_app::{Application, Startup, start};
use webcyclone_builtin_terminal::views::TerminalWindow;
use webcyclone_core::{
    Paths,
    api::commands::{Argument, Commands as _},
};

/// The file in the editor: what the colors of the code are seen on.
const MAIN: &str = r#"/**
 * Orders of the shop: the total of an order with its discount.
 */
import { readFile } from "node:fs/promises";

const MAX_ITEMS = 100;
const pattern = /^[A-Z]{3}-\d+$/;

export interface Item {
  name: string;
  price: number;
  count: number;
}

export class Order {
  private readonly items: Item[] = [];

  constructor(public readonly id: string) {}

  add(item: Item): this {
    if (this.items.length >= MAX_ITEMS) {
      throw new Error(`too many items in ${this.id}`);
    }
    this.items.push(item);
    return this;
  }

  // The discount grows with the size of the order.
  total(discount = 0.05): number {
    const sum = this.items.reduce((all, item) => all + item.price * item.count, 0);
    return Math.round(sum * (1 - discount) * 100) / 100;
  }
}

export async function load(path: string): Promise<Order> {
  const text = await readFile(path, "utf8");
  const order = new Order(pattern.test(path) ? path : "unknown");
  for (const line of text.split("\n")) {
    const [name, price, count] = line.split(";");
    order.add({ name, price: Number(price), count: Number(count) });
  }
  return order;
}
"#;

/// What the terminal runs: the sixteen colors of programs, then the states of the files.
const TYPED: &str = "printf '\\e[30m black \\e[31m red \\e[32m green \\e[33m yellow \\e[34m blue \\e[35m magenta \
                     \\e[36m cyan \\e[37m white\\e[0m\\n\\e[90m black \\e[91m red \\e[92m green \\e[93m yellow \
                     \\e[94m blue \\e[95m magenta \\e[96m cyan \\e[97m white\\e[0m\\n'; git status --short\r";

fn main() {
    let mut args = std::env::args().skip(1);
    let usage = "usage: theme_pictures <work> <light|dark> <file.png> [<toml>]";
    let work = PathBuf::from(args.next().expect(usage));
    let theme = args.next().expect(usage);
    let picture = PathBuf::from(args.next().expect(usage));
    // The arguments of the defaults of the process, such as `-NSAppSleepDisabled YES`, are not settings.
    let more_settings = args.next().filter(|more| !more.starts_with('-'));
    let project = work.join("project");
    let config = work.join("config");
    let home = work.join("home");
    for directory in [&project, &config, &home] {
        std::fs::create_dir_all(directory).expect("the directories of the work");
    }
    let mut settings = format!("[ui]\ntheme = \"themes.{theme}\"\n");
    if let Some(more) = more_settings {
        settings.push_str(&more.replace("\\n", "\n"));
        settings.push('\n');
    }
    std::fs::write(config.join("settings.toml"), settings).expect("settings.toml");
    // The prompt of the picture: the directory and nothing of the user.
    std::fs::write(home.join(".zshrc"), "PROMPT='%1~ %# '\nunset HISTFILE\n").expect(".zshrc");
    repository(&project);
    let startup = Startup {
        paths: Ok(Paths::new(&config)),
        watch_the_disk: false,
        ..Startup::new(project.clone())
    };
    webcyclone_app::gpui_application().run(move |cx| {
        let app = start(startup, |_| {}, cx).expect("the application starts");
        cx.spawn(async move |cx| {
            take_picture(&app, &picture, cx).await;
            println!("DONE");
            cx.update(|cx| cx.quit());
        })
        .detach();
    });
}

/// The project: a file changed since the commit, one added, one git does not know and one it ignores, all of them
/// at the top of the tree; files of other types, a directory of libraries and the directory of git (UI-18, UI-19).
fn repository(project: &Path) {
    let file = |path: &str, text: &str| {
        let path = project.join(path);
        std::fs::create_dir_all(path.parent().expect("a directory")).expect("the directory");
        std::fs::write(path, text).expect("a file of the project");
    };
    file(
        "package.json",
        "{\n  \"name\": \"shop\",\n  \"type\": \"module\"\n}\n",
    );
    file(
        "tsconfig.json",
        "{\n  \"compilerOptions\": { \"strict\": true }\n}\n",
    );
    file(".gitignore", "dist/\nnode_modules/\n");
    file(".editorconfig", "root = true\n");
    file("app.tsx", "export const App = () => <main />;\n");
    file("styles.css", "main { margin: 0; }\n");
    file("logo.svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n");
    file("ci.yml", "on: push\n");
    file("node_modules/react/index.js", "module.exports = {};\n");
    file("README.md", "# Shop\n");
    file("main.ts", &MAIN.replace("0.05", "0.1"));
    file(
        "money.ts",
        "export const cents = (value: number) => Math.round(value * 100);\n",
    );
    git(project, &["init", "-q", "-b", "main"]);
    git(project, &["add", "."]);
    git(project, &["commit", "-q", "-m", "Orders"]);
    let source = std::env::var_os("THEME_PICTURES_SOURCE")
        .map(|path| std::fs::read_to_string(path).expect("the file of THEME_PICTURES_SOURCE"));
    file("main.ts", source.as_deref().unwrap_or(MAIN));
    file("discounts.ts", "export const DISCOUNT = 0.05;\n");
    git(project, &["add", "discounts.ts"]);
    file("order.test.ts", "import { Order } from \"./main\";\n");
    file("dist/main.js", "export {};\n");
}

fn git(directory: &Path, arguments: &[&str]) {
    let date = "@1765000000 +0500";
    let output = Command::new("git")
        .args(arguments)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("HOME", directory)
        .env("GIT_AUTHOR_NAME", "Anna")
        .env("GIT_AUTHOR_EMAIL", "team@example.org")
        .env("GIT_AUTHOR_DATE", date)
        .env("GIT_COMMITTER_NAME", "Anna")
        .env("GIT_COMMITTER_EMAIL", "team@example.org")
        .env("GIT_COMMITTER_DATE", date)
        .env_remove("GIT_DIR")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git is installed");
    assert!(output.status.success(), "git {arguments:?}: {output:?}");
}

async fn pause(cx: &mut AsyncApp, milliseconds: u64) {
    cx.background_executor()
        .timer(Duration::from_millis(milliseconds))
        .await;
}

fn execute(app: &Application, command: &str, args: Vec<Argument>) {
    if let Err(error) = app.runner.execute(command.into(), args) {
        println!("COMMAND {command}: {error}");
    }
}

/// Draws the whole window once, as a frame does.
fn draw(app: &Application, cx: &mut AsyncApp) {
    cx.update(|cx| {
        let _ = cx.update_window(app.window, |_, window, cx| window.draw(cx).clear(cx));
    });
}

fn terminal(app: &Application, cx: &mut AsyncApp) -> Option<Entity<TerminalWindow>> {
    cx.update(|cx| {
        let panel = app
            .main_window
            .read(cx)
            .tool_window("terminal.window", cx)?;
        let view = panel.read(cx).native_view()?.view().clone();
        view.downcast().ok()
    })
}

/// Waits until the screen of the tab in front has `text`.
async fn wait_for_screen(app: &Application, text: &str, cx: &mut AsyncApp) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        let view = terminal(app, cx);
        let screen = view.and_then(|view| {
            cx.update(|cx| {
                let tab = view.read(cx).active_tab()?;
                tab.session.snapshot().map(|snapshot| snapshot.text())
            })
        });
        if screen.is_some_and(|screen| screen.contains(text)) {
            return;
        }
        draw(app, cx);
        pause(cx, 100).await;
    }
    println!("NOT SEEN on the screen of the terminal: {text:?}");
}

async fn take_picture(app: &Application, file: &Path, cx: &mut AsyncApp) {
    app.trust.set(true);
    execute(
        app,
        "editor.open-file",
        vec![
            Argument::new("path", "main.ts"),
            Argument::new("line", 22i64),
        ],
    );
    pause(cx, 1000).await;
    execute(app, "project-tree.toggle", Vec::new());
    pause(cx, 500).await;
    // The file of the editor selected in the tree (UI-13), as Select Opened File does.
    execute(app, "project-tree.select-opened-file", Vec::new());
    pause(cx, 500).await;
    if let Some(path) = std::env::var_os("THEME_PICTURES_REVEAL") {
        let path = path.to_string_lossy().into_owned();
        execute(
            app,
            "editor.open-file",
            vec![Argument::new("path", path.as_str())],
        );
        pause(cx, 1000).await;
        execute(app, "project-tree.select-opened-file", Vec::new());
        pause(cx, 500).await;
    }
    execute(app, "terminal.toggle", Vec::new());
    wait_for_screen(app, "%", cx).await;
    // zsh lets go of what was typed before its prompt.
    pause(cx, 1500).await;
    // The window is not active and gets no frames of the screen: one frame lays the grid out at the size of
    // the panel before the command, as the frames of an active window do.
    draw(app, cx);
    pause(cx, 300).await;
    if let Some(view) = terminal(app, cx) {
        cx.update(|cx| {
            if let Some(tab) = view.read(cx).active_tab() {
                let _ = tab.session.write(TYPED.as_bytes().to_vec());
            }
        });
    }
    wait_for_screen(app, "?? order.test.ts", cx).await;
    // The tree and the highlighter have had their time; a few frames, as the screen would draw them.
    for _ in 0..5 {
        draw(app, cx);
        pause(cx, 300).await;
    }
    let _ = std::fs::remove_file(file);
    let frame =
        cx.update(|cx| cx.update_window(app.window, |_, window, _| window.render_to_image()));
    match frame {
        Ok(Ok(image)) => {
            image.save(file).expect("the picture is written");
            println!("PICTURE {}", file.display());
        }
        Ok(Err(error)) | Err(error) => println!("NO PICTURE {}: {error}", file.display()),
    }
}
