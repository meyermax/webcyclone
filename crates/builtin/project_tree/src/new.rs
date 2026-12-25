//! New ▸ of the window Project (U9, UI-56, docs/decisions/0189): the kinds of files that a person makes there. Most ask
//! for a name and give the file its extension; `package.json` and `.editorconfig` have their names already. The files are
//! made by the core (`editor.create-file`), which opens them.

use webcyclone_plugin_api::{
    commands::{Argument, Command},
    dialogs::TextPrompt,
    errors::ApiError,
    manifest::Contribution,
    menus::{Menu, MenuItem},
    project::EntryKind,
    settings::Settings,
    texts::Message,
    values::{Value, ValueKind},
};

use super::{
    DIRECTORY, ELEMENT, NEW, OPEN_FILE, ProjectTree, ROOT, TEXT, WINDOW, join, parameter, parent,
    text,
};

/// What the field of a name runs.
pub(crate) const CREATE: &str = "project-tree.create";
const KIND: &str = "kind";
/// The commands of the core that make a file, with the text in it, and a directory.
const CREATE_FILE: &str = "editor.create-file";
const CREATE_DIRECTORY: &str = "editor.create-directory";

/// Where the items work: a new file is for one row.
const ON_ONE: &str = "tool-window == project-tree.project && !several-elements";

/// What is made.
enum Makes {
    /// A file, or a directory when the name ends with `/`.
    Anything,
    Directory,
    /// A file whose name has one of the endings; one without them gets the first.
    File(&'static [&'static str]),
    /// A file with this name.
    Named(&'static str),
}

struct Kind {
    /// The name of the command after `project-tree.`, and of the texts.
    name: &'static str,
    title_key: &'static str,
    prompt_key: &'static str,
    makes: Makes,
}

const fn kind(
    name: &'static str,
    title_key: &'static str,
    prompt_key: &'static str,
    makes: Makes,
) -> Kind {
    Kind {
        name,
        title_key,
        prompt_key,
        makes,
    }
}

/// In the order of the menu: the two that make anything, then the languages, then the files with a name of their own.
static KINDS: [Kind; 10] = [
    kind("new", "commands.new", "new.title", Makes::Anything),
    kind(
        "new-directory",
        "commands.new_directory",
        "new.directory",
        Makes::Directory,
    ),
    kind(
        "new-typescript",
        "commands.new_typescript",
        "new.typescript",
        Makes::File(&[".ts", ".mts", ".cts", ".tsx"]),
    ),
    kind(
        "new-tsx",
        "commands.new_tsx",
        "new.tsx",
        Makes::File(&[".tsx"]),
    ),
    kind(
        "new-javascript",
        "commands.new_javascript",
        "new.javascript",
        Makes::File(&[".js", ".mjs", ".cjs", ".jsx"]),
    ),
    kind(
        "new-html",
        "commands.new_html",
        "new.html",
        Makes::File(&[".html", ".htm"]),
    ),
    kind(
        "new-stylesheet",
        "commands.new_stylesheet",
        "new.stylesheet",
        Makes::File(&[".css", ".scss", ".sass", ".less"]),
    ),
    kind(
        "new-json",
        "commands.new_json",
        "new.json",
        Makes::File(&[".json", ".jsonc", ".json5"]),
    ),
    kind(
        "new-package-json",
        "commands.new_package_json",
        "",
        Makes::Named("package.json"),
    ),
    kind(
        "new-editorconfig",
        "commands.new_editorconfig",
        "",
        Makes::Named(".editorconfig"),
    ),
];

/// The groups of the submenu, all of them over the other items of the menu.
fn group_of(makes: &Makes) -> i32 {
    match makes {
        Makes::Anything | Makes::Directory => 1,
        Makes::File(_) => 2,
        Makes::Named(_) => 3,
    }
}

impl Kind {
    fn command(&self) -> String {
        format!("project-tree.{}", self.name)
    }

    /// The id of its field for a name.
    fn prompt(&self) -> String {
        format!("project-tree.name-of-{}", self.name)
    }

    fn by_command(command: &str) -> Option<&'static Self> {
        let name = command.strip_prefix("project-tree.")?;
        KINDS.iter().find(|kind| kind.name == name)
    }

    /// The path in the directory and whether it is a directory, for what the person typed; the error is the key of why it
    /// is not one.
    fn path_of(&self, typed: &str) -> Result<(String, bool), &'static str> {
        let typed = typed.trim();
        let ends_as_a_directory = typed.ends_with('/');
        let name = typed.strip_suffix('/').unwrap_or(typed);
        if name.is_empty() {
            return Err("new.empty");
        }
        let is_name =
            |name: &str| !name.is_empty() && name != "." && name != ".." && !name.contains('\\');
        if !name.split('/').all(is_name) {
            return Err("new.not-a-name");
        }
        match self.makes {
            Makes::Anything => Ok((name.to_owned(), ends_as_a_directory)),
            Makes::Directory => Ok((name.to_owned(), true)),
            Makes::File(_) if ends_as_a_directory => Err("new.not-a-name"),
            Makes::File(endings) => {
                let lower = name.to_lowercase();
                let last = lower.rsplit('/').next().unwrap_or_default();
                // `.css` alone is a name without an extension.
                let has_one = endings
                    .iter()
                    .any(|ending| last.len() > ending.len() && last.ends_with(ending));
                let ending = if has_one { "" } else { endings[0] };
                Ok((format!("{name}{ending}"), false))
            }
            Makes::Named(name) => Ok((name.to_owned(), false)),
        }
    }
}

pub(crate) fn contributions() -> Vec<Contribution> {
    let mut contributions = Vec::new();
    for (order, kind) in (0..).zip(&KINDS) {
        contributions.push(
            Command {
                id: kind.command(),
                title_key: kind.title_key.into(),
                // New File or Directory… is in Find Action everywhere (UI-13).
                condition: (kind.command() != NEW).then(|| ON_ONE.into()),
                parameters: vec![parameter(ELEMENT, false)],
            }
            .into(),
        );
        contributions.push(
            MenuItem {
                command: kind.command(),
                menu: Menu::ToolWindow(WINDOW.into()),
                group: group_of(&kind.makes),
                order,
            }
            .into(),
        );
        if !kind.prompt_key.is_empty() {
            contributions.push(
                TextPrompt {
                    id: kind.prompt(),
                    title_key: kind.prompt_key.into(),
                    placeholder_key: match kind.makes {
                        Makes::Anything => Some("new.placeholder".into()),
                        _ => None,
                    },
                    command: CREATE.into(),
                }
                .into(),
            );
        }
    }
    contributions.push(
        // Only the fields run it: a required parameter keeps it out of Find Action.
        Command {
            id: CREATE.into(),
            title_key: "commands.create".into(),
            condition: None,
            parameters: vec![
                parameter(TEXT, true),
                parameter(DIRECTORY, false),
                parameter(KIND, false),
            ],
        }
        .into(),
    );
    contributions
}

/// How far the lines of a new file go in, as the settings of the editor say.
struct Indent {
    size: usize,
    with_tabs: bool,
}

impl Indent {
    fn of(settings: &dyn Settings) -> Self {
        let size = match settings.get("editor.indent-size".into()) {
            Ok(Value::Integer(size)) => usize::try_from(size).unwrap_or(2).clamp(1, 16),
            _ => 2,
        };
        let with_tabs = settings.get("editor.indent-with-tabs".into());
        Self {
            size,
            with_tabs: matches!(with_tabs, Ok(Value::Boolean(true))),
        }
    }

    fn text(&self) -> String {
        match self.with_tabs {
            true => "\t".to_owned(),
            false => " ".repeat(self.size),
        }
    }
}

/// The text a new file begins with; nothing for most.
fn beginning(path: &str, directory: &str, indent: &Indent) -> Option<String> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let step = indent.text();
    if name == "package.json" {
        let package = directory.rsplit('/').next().unwrap_or_default();
        let package = package_name(package);
        return Some(format!(
            "{{\n{step}\"name\": \"{package}\",\n{step}\"version\": \"1.0.0\"\n}}\n"
        ));
    }
    if name == ".editorconfig" {
        let style = if indent.with_tabs { "tab" } else { "space" };
        let size = indent.size;
        return Some(format!(
            "root = true\n\n[*]\ncharset = utf-8\nend_of_line = lf\nindent_style = {style}\nindent_size = {size}\n\
             insert_final_newline = true\ntrim_trailing_whitespace = true\n"
        ));
    }
    let lower = name.to_lowercase();
    if lower.ends_with(".html") || lower.ends_with(".htm") {
        let title = name.rsplit_once('.').map_or(name, |(title, _)| title);
        let title = title.replace('&', "&amp;").replace('<', "&lt;");
        return Some(format!(
            "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n{step}<meta charset=\"UTF-8\">\n{step}<title>{title}</title>\n\
             </head>\n<body>\n\n</body>\n</html>\n"
        ));
    }
    None
}

/// The name of a package after its directory: small letters, digits and `-`, `.`, `_`.
fn package_name(directory: &str) -> String {
    let may_stay = |letter: char| match letter.to_ascii_lowercase() {
        letter @ ('a'..='z' | '0'..='9' | '-' | '.' | '_') => letter,
        _ => '-',
    };
    let name: String = directory.chars().map(may_stay).collect();
    let name = name.trim_matches(['-', '.', '_']);
    match name.is_empty() {
        true => "untitled".to_owned(),
        false => name.to_owned(),
    }
}

impl ProjectTree {
    /// One of the items of New ▸ was chosen; `None`: the command is not one of them.
    pub(crate) async fn new_of(
        &self,
        command: &str,
        args: &[Argument],
    ) -> Option<Result<(), ApiError>> {
        let kind = Kind::by_command(command)?;
        let directory = match text(args, ELEMENT) {
            None => ROOT.to_owned(),
            Some(id) if self.is_file(&id) => parent(&id),
            Some(id) => id,
        };
        Some(match kind.makes {
            Makes::Named(name) => self.make_named(name, &directory).await,
            _ => self.ask_name(kind, &directory, String::new(), None),
        })
    }

    /// The field for the name of what is made in the directory.
    fn ask_name(
        &self,
        kind: &Kind,
        directory: &str,
        typed: String,
        error: Option<Message>,
    ) -> Result<(), ApiError> {
        let args = vec![
            Argument::new(DIRECTORY, directory),
            Argument::new(KIND, kind.name),
        ];
        let dialogs = &self.host.dialogs;
        dialogs.ask_text(kind.prompt(), typed, error, args)
    }

    /// A file that has one name only: it is opened when the directory has it already.
    async fn make_named(&self, name: &str, directory: &str) -> Result<(), ApiError> {
        let path = join(directory, name);
        let entries = self
            .host
            .project
            .read_directory(directory.to_owned())
            .await?;
        if entries.iter().any(|entry| entry.name == name) {
            let args = vec![Argument::new("path", path.clone())];
            self.host.commands.execute(OPEN_FILE.into(), args)?;
            return self.reveal(&path);
        }
        self.make(&path, false)
    }

    fn make(&self, path: &str, is_directory: bool) -> Result<(), ApiError> {
        let mut args = vec![Argument::new("path", path)];
        let command = match is_directory {
            true => CREATE_DIRECTORY,
            false => {
                let indent = Indent::of(&*self.host.settings);
                let begins = beginning(path, &parent(path), &indent);
                args.extend(begins.map(|begins| Argument::new(TEXT, begins)));
                CREATE_FILE
            }
        };
        self.host.commands.execute(command.into(), args)?;
        // Shown when the core says it is there.
        self.reveal(path)
    }

    /// What the field gave; `/` between names makes the directories above it. A name that is not one, or one the project
    /// has, asks again with why under the field.
    pub(crate) async fn create(&self, args: Vec<Argument>) -> Result<(), ApiError> {
        let typed = text(&args, TEXT).unwrap_or_default();
        let directory = text(&args, DIRECTORY).unwrap_or_default();
        let kind = text(&args, KIND);
        let kind = kind.and_then(|name| KINDS.iter().find(|kind| kind.name == name));
        let kind = kind.unwrap_or(&KINDS[0]);
        let again = |key: &str| {
            let error = Message {
                key: key.into(),
                arguments: Vec::new(),
            };
            self.ask_name(kind, &directory, typed.clone(), Some(error))
        };
        let (name, is_directory) = match kind.path_of(&typed) {
            Ok(path) => path,
            Err(why) => return again(why),
        };
        // What the project has on the way: a file where a directory has to be, or the name itself.
        let names: Vec<&str> = name.split('/').collect();
        let mut at = directory.clone();
        for (index, name) in names.iter().enumerate() {
            let entries = match self.host.project.read_directory(at.clone()).await {
                Ok(entries) => entries,
                // Not there: neither is what is below it.
                Err(_) => break,
            };
            let Some(found) = entries.iter().find(|entry| entry.name == *name) else {
                break;
            };
            let last = index + 1 == names.len();
            if last {
                return again("new.taken");
            }
            if found.kind != EntryKind::Directory {
                return again("new.under-a-file");
            }
            at = join(&at, name);
        }
        self.make(&join(&directory, &name), is_directory)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// U9: a name gets the extension of its kind unless it has one of them; a name of any file is as it was typed.
    #[test]
    fn u9_a_name_gets_the_extension_of_its_kind() {
        let of = |kind: &str, typed: &str| {
            let kind = Kind::by_command(&format!("project-tree.{kind}")).expect("the kind");
            kind.path_of(typed)
        };
        let file = |path: &str| Ok((path.to_owned(), false));
        let directory = |path: &str| Ok((path.to_owned(), true));
        assert_eq!(of("new", " a/b.txt "), file("a/b.txt"));
        assert_eq!(of("new", "a/b/"), directory("a/b"));
        assert_eq!(of("new-directory", "a/b"), directory("a/b"));
        assert_eq!(of("new-directory", "a/b/"), directory("a/b"));
        assert_eq!(of("new-typescript", "user"), file("user.ts"));
        assert_eq!(of("new-typescript", "a/user.test"), file("a/user.test.ts"));
        assert_eq!(of("new-typescript", "user.d.ts"), file("user.d.ts"));
        assert_eq!(of("new-typescript", "User.TSX"), file("User.TSX"));
        assert_eq!(of("new-stylesheet", "a.scss"), file("a.scss"));
        assert_eq!(of("new-stylesheet", ".css"), file(".css.css"));
        assert_eq!(of("new-javascript", "a.ts"), file("a.ts.js"));
        assert_eq!(of("new-html", ""), Err("new.empty"));
        assert_eq!(of("new-html", "a/"), Err("new.not-a-name"));
        for typed in ["../a", "a//b", "a\\b", "."] {
            assert_eq!(of("new", typed), Err("new.not-a-name"), "{typed}");
        }
        assert!(Kind::by_command("project-tree.create").is_none());
        assert!(Kind::by_command("editor.new").is_none());
    }

    /// U9: what a new file begins with.
    #[test]
    fn u9_a_new_file_begins_with_its_text() {
        let two = Indent {
            size: 2,
            with_tabs: false,
        };
        let tabs = Indent {
            size: 4,
            with_tabs: true,
        };
        assert_eq!(beginning("a/user.ts", "a", &two), None);
        let package = beginning("My App/package.json", "My App", &two).unwrap();
        assert_eq!(
            package,
            "{\n  \"name\": \"my-app\",\n  \"version\": \"1.0.0\"\n}\n"
        );
        let package = beginning("package.json", "", &tabs).unwrap();
        assert!(package.contains("\t\"name\": \"untitled\""), "{package}");
        let config = beginning(".editorconfig", "", &tabs).unwrap();
        assert!(
            config.contains("indent_style = tab\nindent_size = 4\n"),
            "{config}"
        );
        let page = beginning("a/R&D <1>.html", "a", &two).unwrap();
        assert!(page.contains("  <title>R&amp;D &lt;1></title>\n"), "{page}");
    }
}
