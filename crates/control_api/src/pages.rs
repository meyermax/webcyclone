//! The pages of `docs/agent` made from data (AG-6, AG-7; docs/decisions/0100): `errors.md` from the codes of
//! [`crate::codes`], `closed.md` from [`crate::policy`], and the parts of `port.md` that come from the task of a port
//! (docs/decisions/0132): its rules, the steps after the sources are written, its codes. A test compares the pages in
//! the repository with these, and `sh scripts/update-plugin-api.sh` writes them, like the reference of the methods.

use std::{collections::BTreeMap, fmt::Write as _};

use webcyclone_core::{EXTERNAL_TOOL, ErrorCode, QUICK_LIST};

use crate::{
    codes,
    policy::{CLOSED, CLOSED_SETTINGS, PROGRAM_SETTINGS, RUN_ONE_OF_THEM, WHEN_UNSAVED},
};

/// Where the page of the error codes is, from the root of the repository.
pub const ERRORS_PAGE: &str = "docs/agent/errors.md";

/// Where the page of what is closed to an agent is.
pub const CLOSED_PAGE: &str = "docs/agent/closed.md";

/// Where the page of the port of a plugin to Rust is: written by hand but for its parts of [`port_parts`].
pub const PORT_PAGE: &str = "docs/agent/port.md";

/// What opens and closes a part of a page made from data: `<!-- made: rules -->` … `<!-- end -->`.
const MADE: &str = "<!-- made: ";
const END: &str = "<!-- end -->";

/// The parts of `port.md` made from data, by name: the rules of the task of a port, the steps after the sources are
/// written — only the ones whose methods answer, as in the task —, and the codes of a port, each a link to the page of
/// errors without a second text.
pub fn port_parts() -> Vec<(&'static str, String)> {
    port_parts_with(&|method| !crate::not_yet::is_waiting(method))
}

/// [`port_parts`] as if the methods `answers` says were the ones that answer: for the tests of the steps that a
/// waiting method leaves out, as `port_task::task_with`.
pub fn port_parts_with(answers: &dyn Fn(&str) -> bool) -> Vec<(&'static str, String)> {
    let mut rules = String::new();
    for rule in crate::port_task::RULES {
        let _ = writeln!(rules, "- {rule}");
    }
    let after = crate::port_task::AFTER
        .iter()
        .filter(|(method, _)| answers(method));
    let mut steps = String::new();
    let mut number = 5;
    for (_, sentence) in after {
        let _ = writeln!(steps, "{number}. {sentence}");
        number += 1;
    }
    if number == 5 {
        let _ = writeln!(
            steps,
            "5. This WebCyclone cannot compile a port or turn it on yet: write the sources, which a later version \
             checks."
        );
    } else if !crate::port_task::turns_on(answers) {
        let _ = writeln!(steps, "\n{}", crate::port_task::NOT_TURNED_ON);
    }
    let mut port_codes: Vec<&str> = codes::every()
        .iter()
        .map(|explained| explained.code)
        .filter(|code| code.starts_with("port.") || *code == "plugin.module-refused")
        .collect();
    port_codes.sort_unstable();
    let mut listed = String::new();
    for code in port_codes {
        let _ = writeln!(listed, "- `{code}`");
    }
    vec![("rules", rules), ("after", steps), ("codes", listed)]
}

/// `page` with each part between `<!-- made: <name> -->` and `<!-- end -->` replaced by the text `parts` gives it; a
/// part of the page without its text, or a text without its part, is an error that names it.
pub fn with_parts(page: &str, parts: &[(&str, String)]) -> Result<String, String> {
    let mut out = String::new();
    let mut rest = page;
    let mut used = Vec::new();
    while let Some(start) = rest.find(MADE) {
        let after = &rest[start + MADE.len()..];
        let close = after
            .find(" -->\n")
            .ok_or_else(|| "a part opens without ` -->` and the end of its line".to_owned())?;
        let name = &after[..close];
        let text = parts
            .iter()
            .find(|(part, _)| *part == name)
            .map(|(_, text)| text)
            .ok_or_else(|| format!("the page has a part `{name}` that nothing makes"))?;
        let body = &after[close + " -->\n".len()..];
        let end = body
            .find(END)
            .ok_or_else(|| format!("the part `{name}` has no `{END}`"))?;
        out.push_str(&rest[..start + MADE.len() + close + " -->\n".len()]);
        out.push_str(text);
        rest = &body[end..];
        used.push(name.to_owned());
    }
    out.push_str(rest);
    for (name, _) in parts {
        if !used.iter().any(|used| used == name) {
            return Err(format!("the page has no part `{name}`"));
        }
    }
    Ok(out)
}

/// What a code is about, by the part before its dot.
fn area_title(area: &str) -> &'static str {
    match area {
        "agent" => "Agents started from WebCyclone",
        "api" => "The contract of plugins",
        "app" => "The application",
        "background" => "Background work",
        "bookmarks" => "Bookmarks",
        "call" => "Calls of plugins and their limits",
        "changes" => "The repository of the configuration and its rollback",
        "clipboard" => "The clipboard (service of plugins)",
        "commands" => "Commands",
        "conditions" => "Conditions of keys and contributions",
        "contract" => "The extension points (`contract.*`)",
        "contribution" => "Contributions of `plugin.toml`",
        "control" => "The control API itself",
        "debugger" => "The debugger of Node.js",
        "decorations" => "Decorations",
        "diagnostics" => "Diagnostics",
        "dialogs" => "Dialogs and questions to the person",
        "docs" => "This documentation (`docs.*`)",
        "documents" => "Documents",
        "downloads" => "Downloads",
        "editor" => "The editor",
        "file-templates" => "Templates of files",
        "git" => "The built-in git",
        "host" => "The host of plugins",
        "grammar" => "Grammars of languages",
        "keymap" => "Keys and the keymap",
        "language-servers" => "Language servers",
        "languages" => "Languages",
        "lsp" => "The built-in language servers and Prettier",
        "manifest" => "`plugin.toml` and the strings of a plugin",
        "markdown" => "Markdown",
        "native-views" => "Views of built-in plugins",
        "navigation" => "Navigation",
        "notifications" => "Notifications",
        "packages" => "The packages of `package.json`",
        "paths" => "Directories of WebCyclone",
        "permissions" => "Permissions of plugins",
        "pick-lists" => "Lists to choose from",
        "plugin" => "Plugins: loading, running, freezing",
        "plugins" => "The built-in plugin Plugins",
        "port" => "Porting a plugin to Rust",
        "processes" => "Programs a plugin runs",
        "project" => "Projects and their files",
        "project-tree" => "The project tree",
        "recording" => "Recordings of the calls of a plugin",
        "replay" => "Replays of recordings (`plugins.test`)",
        "scratches" => "Scratch files",
        "search" => "Search",
        "secrets" => "Secrets of plugins",
        "settings" => "Settings",
        "shell" => "Scripts of the shell",
        "status-bar" => "The status bar",
        "storage" => "The storage of a plugin",
        "strings" => "Texts of plugins",
        "styles" => "Style sheets",
        "system" => "The system",
        "terminal" => "The built-in terminal",
        "terminals" => "Terminals for plugins",
        "text" => "Positions in texts",
        "themes" => "Themes",
        "todo" => "TODO items",
        "tool-windows" => "Tool windows",
        "trust" => "Trust of projects",
        "typescript" => "TypeScript of a plugin",
        "ui" => "The window",
        "vcs" => "Version control",
        _ => "Other",
    }
}

/// The page of every error code.
pub fn errors_page() -> String {
    let mut by_area: BTreeMap<&str, Vec<codes::Explained>> = BTreeMap::new();
    for explained in codes::every() {
        let area = explained
            .code
            .split_once('.')
            .map_or(explained.code, |(area, _)| area);
        by_area.entry(area).or_default().push(explained);
    }
    // How many there are is not said: two branches with a code each would merge into a page with a wrong number.
    let mut page = String::new();
    page.push_str(
        "# Error codes\n\n\
         <!-- Generated from the codes of WebCyclone; do not edit. -->\n\n\
         Every error an agent meets has a `code` that never changes its meaning, and with it `place` — where it \
         happened —, `message`, `expected` and `fix`. An error in the files of a plugin also has `source`: the path \
         from the folder of the plugin and the position, line and character from zero. The control API gives the \
         error as `error.data` of JSON-RPC, as `{\"error\": {…}}` from `webcyclone ctl` (exit code 1) and as the \
         text of a failed tool in MCP; a plugin gets it as the `ApiError` a service throws. Act on `code` and \
         `fix`: the `fix` of the error itself is usually more precise than the one below.\n\n\
         The list is every code the control API, the core, the host and the engine of plugins, the converter of \
         TypeScript, the application and its built-in plugins give. A plugin may throw codes of its own, which are \
         not here. What an agent may not do at all, and the codes it gets then, is in [closed.md](closed.md).\n\n",
    );
    page.push_str("Areas: ");
    let areas: Vec<String> = by_area.keys().map(|area| format!("`{area}`")).collect();
    page.push_str(&areas.join(", "));
    page.push_str(".\n");
    for (area, explained) in by_area {
        let _ = write!(page, "\n## `{area}` — {}\n\n", area_title(area));
        for explained in explained {
            let _ = write!(page, "- `{}`: {}.", explained.code, explained.meaning);
            if let Some(place) = explained.place {
                let _ = write!(page, " Where: {place}.");
            }
            let _ = writeln!(page, " Fix: {}.", explained.fix);
        }
    }
    page
}

fn table_of(code: ErrorCode, page: &mut String) {
    page.push_str("| Command | What it does | What to do instead |\n| --- | --- | --- |\n");
    for row in CLOSED.iter().filter(|row| row.code == code) {
        let _ = writeln!(
            page,
            "| `{}` | {} | {} |",
            row.command, row.why, row.instead
        );
    }
}

/// The page of what is closed to an agent.
pub fn closed_page() -> String {
    let mut page = String::new();
    page.push_str(
        "# What is closed to an agent\n\n\
         <!-- Generated from the rules of the control API; do not edit. -->\n\n\
         An agent changes the files of the configuration, runs commands, creates, reloads, freezes, records and \
         tests plugins. What changes the configuration — settings, keys, the folders of plugins, recordings — is a \
         change that rolls back with `changes.rollback`; what a command does outside of it — a file of the project, \
         a branch of git — is not. What a person must decide stays \
         the person's: no method does it, and the commands that would are refused on every way in (the socket, \
         `webcyclone ctl` and MCP) before they run, with the code and a `fix` that says what to do instead.\n\n\
         ## What no method does\n\n\
         The control API has no method that does these, and none can be added without a decision of the people who \
         make WebCyclone. Tell the person what is needed; they do it in WebCyclone.\n\n\
         | Not given | What you see instead | What to do |\n| --- | --- | --- |\n\
         | Allow a permission a plugin asks for | `plugins.list`: the plugin `waits-for-permissions` (it never ran), or `asking: true` with the new permission `granted: false, new: true` (it runs with what was allowed before); its call without the permission throws `permissions.not-granted` | Tell the person which plugin asks for what: they answer in the window Plugins |\n\
         | Trust a project | `plugins.list`: the plugins of the project are `untrusted-project`; `plugins.reload` of one is `plugin.not-now` | Ask the person to trust the project |\n\
         | Turn on a plugin the person turned off | `plugins.list`: `disabled`; `plugins.reload` is `plugin.not-now` | Ask the person to turn it on in the window Plugins |\n\
         | Answer a question or a confirmation | `commands.confirmation-only` for the command of an answer; a question a plugin asks in a call of an agent is `dialogs.not-asked` | Ask the person to run the command that asks, and to answer it |\n\
         | Read a secret or the clipboard | `control.person-only` and `control.clipboard`; no method reads them, and a plugin gets the same refusals in a call an agent started. A plugin whose code you changed — `plugins.create`, `changes.commit` of its files, a rollback to your code — loses the clipboard and the secrets the person allowed it until they answer again: `plugins.list` says `asking: true`, and its call gets `permissions.not-granted` | Pass values in parameters and files |\n\
         | Change what the control API may do | `settings.set` of `app.control-api` is `control.person-only` | Ask the person |\n\n\
         The person sees each change of an agent in a notification with Undo, named by the name of the agent (`--agent` \
         of `webcyclone ctl`, the name of the client of MCP).\n\n\
         ## Commands `commands.execute` refuses\n\n\
         `commands.list` names each with `closed`: the code below.\n\n\
         ### Only a person runs them: `control.person-only`\n\n",
    );
    table_of(ErrorCode::ControlPersonOnly, &mut page);
    let _ = writeln!(
        page,
        "\nAnd every command `{EXTERNAL_TOOL}…`: it starts a program that the person wrote into the file of their \
         external tools. Run the program yourself."
    );
    page.push_str("\n### The clipboard of the system: `control.clipboard`\n\n");
    table_of(ErrorCode::ControlClipboard, &mut page);
    page.push_str(
        "\n### A window where a person chooses, types or confirms: `dialogs.not-asked`\n\n\
         Nothing is chosen or confirmed for the person, and no window jumps up in front of them because of an \
         agent.\n\n",
    );
    table_of(ErrorCode::DialogsNotAsked, &mut page);
    let _ = writeln!(
        page,
        "\nAnd every command `{QUICK_LIST}…`, which opens a quick list of the person: {RUN_ONE_OF_THEM}."
    );
    let unsaved = WHEN_UNSAVED.map(|command| format!("`{command}`"));
    let [others @ .., last] = &unsaved;
    let others = others.join(", ");
    let _ = write!(
        page,
        "\n### While a document is not saved: `dialogs.not-asked`\n\n\
         {others} and {last} ask the person what to do with a document that is not saved: refused while a document \
         of the project has changes that are not on the disk, run without a window otherwise. Save first with \
         `editor.save-all`.\n\n\
         ### The answers of questions: `commands.confirmation-only`\n\n\
         A command that answers a question of a plugin (its confirmation) runs only from the button the person \
         presses. The command that asks the question does not ask it when an agent runs it (`dialogs.not-asked`): \
         ask the person to run it and to answer.\n\n"
    );
    page.push_str(
        "## Settings only a person changes\n\n\
         `settings.set` and `settings.reset` refuse them with `control.person-only`. Every other setting of \
         `settings.list` an agent changes, and each change rolls back.\n\n\
         | Setting | What it does |\n| --- | --- |\n",
    );
    for setting in CLOSED_SETTINGS {
        let _ = writeln!(page, "| `{}` | {} |", setting.key, setting.why);
    }
    let _ = writeln!(
        page,
        "\nAnd {PROGRAM_SETTINGS}. `settings.list` says `closed` of each. A `changes.commit` of `settings.toml` that \
         changes one of them, and a `changes.rollback` that would, are refused the same way; edit the file back."
    );
    page.push_str(
        "\n## Keys for a closed command\n\n\
         `keymap.bind` gives keys to a command closed to an agent only when the person could not press them meaning \
         something else: Cmd or Ctrl in every keystroke, keys no other binding and no shortcut of the system uses — \
         also keys of the default keymap or of a plugin that `keymap.unbind` or the person took away: the person \
         knows them for that. Other keys are `keymap.invalid-keys`: the person would run the closed command without \
         wanting to. A command only a person runs never takes keys a binding of the default keymap or of a plugin \
         has: a plugin that binds the keys later keeps them, and `commands.list` gives the command none.\n\n\
         ## A plugin in a call an agent started\n\n\
         A call of an agent is every call of a plugin that a method of the control API makes run: the command \
         `commands.execute` runs — and what that command runs in turn —, the events of the documents a command of \
         the editor changes, the top level of its code when `plugins.reload`, `plugins.freeze`, `plugins.unfreeze`, \
         `recording.start`, `plugins.test`, `changes.commit`, `changes.rollback` or `plugins.port-activate` loads it \
         again — its version in Rust too —, its handler of settings after `settings.set` and `settings.reset`, the \
         handlers of its windows and of its search source that `tool-windows.content`, `tool-windows.event` and \
         `search.results` ask. Whatever the person allowed the plugin, in that call:\n\n\
         | The plugin calls | It gets |\n| --- | --- |\n\
         | `clipboard.readText`, `clipboard.writeText` | `control.clipboard` |\n\
         | `secrets.get`, `secrets.set`, `secrets.delete` | `control.person-only` |\n\
         | `dialogs.askText`, `dialogs.confirm`, `pickLists.show` | `dialogs.not-asked`: no window opens |\n\
         | `system.openUrl`, `commands.execute(\"editor.open-file\", …)` | `dialogs.not-asked`: the focus and the editor stay where they are |\n\
         | `commands.execute` of a command closed to an agent | the code of the command in the tables above |\n\
         | `toolWindows.show` or `toolWindows.toggle` with the focus | the window shows, the focus stays where it was |\n\n\
         The message of such a refusal says that an agent of the control API started the call. What a plugin with the \
         permission `secrets` or `clipboard = [\"read\"]` drew for the person is not read from the screen either: \
         `window.elements` and `window.picture` say it is `withheld`, and `tool-windows.content` asks the plugin as \
         your call. Everything else — \
         documents, files and programs by the plugin's permissions, the status bar, notifications, its storage — \
         works as when the person runs the command. To test the part of a plugin that asks the person, ask the \
         person to run its command.\n",
    );
    page
}
