//! The methods that read what the person sees of the plugins (docs/decisions/0107; review B of stage 5, finding A3;
//! AG-2, AG-1, AG-5, AG-6, SEC-1, AR-4, REL-1) against the running application with a real third-party plugin in
//! TypeScript, through the socket, `webcyclone ctl` and the bridge of MCP: the content of each kind of tool window as
//! the window draws it, the results of a search source, the notifications about the plugin with their history, its
//! items of the status bar — and what each refuses, with what to do.

use std::rc::Rc;

use gpui_kit::{Role, TestAppContext, test::TestWindowExt as _};
use serde_json::{Value, json};
use webcyclone_core::api::commands::Argument;
use webcyclone_ui::tool_window_element_id;

use crate::{
    control_calls::{Api, Face, api},
    support::{Profile, Running},
};

pub const PLUGIN: &str = "acme.sees";
pub const TABLE: &str = "acme.sees.table";
pub const LIST: &str = "acme.sees.list";
pub const TREE: &str = "acme.sees.tree";
pub const TEXT: &str = "acme.sees.text";
pub const FORM: &str = "acme.sees.form";
pub const SOURCE: &str = "acme.sees.find";
pub const ITEM: &str = "acme.sees.count";
pub const NOTIFICATION: &str = "acme.sees.done";

pub const MANIFEST: &str = r#"id = "acme.sees"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[[command]]
id = "acme.sees.toggle-table"
title-key = "commands.toggle"

[[command]]
id = "acme.sees.toggle-list"
title-key = "commands.toggle"

[[command]]
id = "acme.sees.toggle-tree"
title-key = "commands.toggle"

[[command]]
id = "acme.sees.toggle-text"
title-key = "commands.toggle"

[[command]]
id = "acme.sees.toggle-form"
title-key = "commands.toggle"

[[command]]
id = "acme.sees.clear"
title-key = "commands.clear"

[[command]]
id = "acme.sees.break"
title-key = "commands.break"

[[command]]
id = "acme.sees.count"
title-key = "commands.count"

[[command]]
id = "acme.sees.hide"
title-key = "commands.hide"

[[command]]
id = "acme.sees.notify"
title-key = "commands.notify"

[[command]]
id = "acme.sees.unnotify"
title-key = "commands.unnotify"

[[command]]
id = "acme.sees.apply"
title-key = "commands.apply"
parameters = [
  { name = "pattern", kind = "text", required = true },
  { name = "limit", kind = "integer" },
  { name = "strict", kind = "boolean" },
  { name = "mode", kind = "text" },
]

[[tool-window]]
id = "acme.sees.table"
title-key = "windows.table"
location = "right"
toggle-command = "acme.sees.toggle-table"
content = { table = { columns = [{ id = "file", title-key = "columns.file", kind = "text" }, { id = "lines", title-key = "columns.lines", kind = "number", sortable = true }, { id = "big", title-key = "columns.big", kind = "check" }] } }
open-at-start = false

[[tool-window]]
id = "acme.sees.list"
title-key = "windows.list"
location = "bottom"
toggle-command = "acme.sees.toggle-list"
content = "list"
open-at-start = false

[[tool-window]]
id = "acme.sees.tree"
title-key = "windows.tree"
location = "left"
toggle-command = "acme.sees.toggle-tree"
content = "tree"
open-at-start = false

[[tool-window]]
id = "acme.sees.text"
title-key = "windows.text"
location = "bottom"
toggle-command = "acme.sees.toggle-text"
content = "text"
open-at-start = false

[[tool-window]]
id = "acme.sees.form"
title-key = "windows.form"
location = "right"
toggle-command = "acme.sees.toggle-form"
content = "form"
open-at-start = false

[[search-source]]
id = "acme.sees.find"
kind = "symbols"

[[status-item]]
id = "acme.sees.count"
side = "right"
order = 5
initial = { text = { key = "status.none" }, level = "normal", command = "acme.sees.count" }

[[notification]]
id = "acme.sees.done"
severity = "warning"
text-key = "notifications.done"
actions = [{ title-key = "notifications.again", command = "acme.sees.notify" }]
"#;

pub const STRINGS: &str = r#"name = "Sees"

[commands]
toggle = "Sees: Show or Hide"
clear = "Sees: Clear"
break = "Sees: Break"
count = "Sees: Count Again"
hide = "Sees: Hide the Count"
notify = "Sees: Notify"
unnotify = "Sees: Take the Notification Back"
apply = "Sees: Apply"

[windows]
table = "Sizes"
list = "Things"
tree = "Fruits"
text = "Notes"
form = "Filter"

[columns]
file = "File"
lines = "Lines"
big = "Big"

[fields]
pattern = "Pattern"
pattern-help = "What the names have"
limit = "At most"
strict = "Strict"
mode = "Mode"
placeholder = "a word"
submit = "Apply"

[status]
none = "Not counted"
count = "Counted: %{count}"
tip = "How many times"

[notifications]
done = "Counted %{count} files"
again = "Again"
"#;

pub const MAIN: &str = r#"import { notifications, search, statusBar, toolWindows, type FormContent, type ListItem, type Plugin, type TablePage, type TreeNode } from "webcyclone:plugin";

const files: [string, number][] = [["src/cart.ts", 1204], ["src/index.ts", 8], ["src/money.ts", 75]];
let listed: string[] = ["Short", "x".repeat(550) + "needle" + "y".repeat(100), "two\nlines"];
let broken = false;
let counted = 0;

function node(id: string, label: string, expandable: boolean): TreeNode {
  return { id, label: { tag: "data", val: label }, matches: [], expandable, expanded: expandable, busy: false };
}

export default {
  commandHandler: {
    run(command) {
      if (command.startsWith("acme.sees.toggle-")) {
        toolWindows.toggle("acme.sees." + command.slice("acme.sees.toggle-".length));
      } else if (command === "acme.sees.clear") {
        listed = [];
        toolWindows.refresh("acme.sees.list", undefined);
      } else if (command === "acme.sees.break") {
        broken = true;
        toolWindows.refresh("acme.sees.list", undefined);
      } else if (command === "acme.sees.count") {
        counted += 1;
        statusBar.update("acme.sees.count", {
          text: { key: "status.count", arguments: [{ name: "count", value: String(counted) }] },
          tooltip: { key: "status.tip", arguments: [] },
          level: "warning",
          command: "acme.sees.count",
        });
      } else if (command === "acme.sees.hide") {
        statusBar.update("acme.sees.count", undefined);
      } else if (command === "acme.sees.notify") {
        notifications.show("acme.sees.done", [{ name: "count", value: String(files.length) }]);
      } else if (command === "acme.sees.unnotify") {
        notifications.hide("acme.sees.done");
      }
    },
  },
  toolWindowHandler: {
    tableRows(window, sort, first, count): TablePage {
      const rows = [...files];
      if (sort !== undefined) {
        rows.sort((a, b) => (sort.descending ? b[1] - a[1] : a[1] - b[1]));
      }
      return {
        total: rows.length,
        first,
        rows: rows.slice(first, first + count).map(([file, lines]) => ({
          id: file,
          cells: [
            { tag: "label", val: { tag: "data", val: file } },
            { tag: "number", val: lines },
            { tag: "check", val: lines > 100 },
          ],
        })),
      };
    },
    listItems(): ListItem[] {
      if (broken) {
        throw new Error("the list is broken");
      }
      return listed.map((text, index) => ({
        id: `item-${index}`,
        label: { tag: "data", val: text },
        matches: index === 1 ? [{ start: 550, end: 556 }] : [],
        detail: index === 0 ? "first" : undefined,
        check: index === 0 ? true : undefined,
      }));
    },
    treeChildren(window, parent): TreeNode[] {
      if (parent === undefined) {
        return [node("fruits", "Fruits", true), node("nuts", "Nuts", true)];
      }
      return parent === "fruits" ? [node("apple", "Apple", false), node("pear", "Pear", false)] : [];
    },
    text(): string {
      return "line one\nline two\n";
    },
    form(): FormContent {
      return {
        fields: [
          { id: "pattern", labelKey: "fields.pattern", descriptionKey: "fields.pattern-help", required: true, kind: { tag: "text", val: { value: "TODO", placeholderKey: "fields.placeholder" } } },
          { id: "limit", labelKey: "fields.limit", required: false, kind: { tag: "number", val: { value: 3, min: 1, max: 10, integer: true } } },
          { id: "strict", labelKey: "fields.strict", required: false, kind: { tag: "check", val: true } },
          { id: "mode", labelKey: "fields.mode", required: false, kind: { tag: "choice", val: { value: "b", choices: [{ value: "a", label: { tag: "data", val: "All" } }, { value: "b", label: { tag: "data", val: "Best" } }] } } },
        ],
        submit: { titleKey: "fields.submit", command: "acme.sees.apply" },
      };
    },
  },
  searchHandler: {
    search(source, query) {
      const all = [
        { label: "build", matches: [{ start: 0, end: 3 }], detail: "package.json", rank: 0, target: { tag: "location" as const, val: { path: "package.json", range: { start: { line: 4, character: 5 }, end: { line: 4, character: 10 } } } } },
        { label: "build:prod", matches: [], rank: 5, target: { tag: "file" as const, val: "package.json" } },
        { label: "rebuild", matches: [], rank: 0, target: { tag: "command" as const, val: { command: "acme.sees.notify", arguments: [{ name: "why", value: { tag: "text" as const, val: "x" } }] } } },
      ];
      search.add(query.run, all.filter((result) => result.label.includes(query.text)));
    },
  },
} satisfies Plugin;
"#;

/// The engine and the converter compiled once for the tests of a run.
pub fn cache() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("plugin-lifecycle-cache")
}

/// Writes a global plugin as an agent does.
pub fn write(profile: &Profile, id: &str, manifest: &str, strings: &str, main: &str) {
    let folder = profile.plugins().join(id);
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::create_dir_all(folder.join("strings")).unwrap();
    std::fs::write(folder.join("plugin.toml"), manifest).unwrap();
    std::fs::write(folder.join("strings/en.toml"), strings).unwrap();
    if !main.is_empty() {
        std::fs::write(folder.join("src/main.ts"), main).unwrap();
    }
}

/// Lets the threads of the host of plugins work until `done`: the executor of the test may park meanwhile.
pub fn settle_until(running: &Running, what: &str, done: impl Fn() -> bool) {
    for _ in 0..4000 {
        if done() {
            return;
        }
        running.settle();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("not {what} in time: {:#?}", running.app.plugins.statuses());
}

/// The application with the plugin `acme.sees`, registered, its window drawn once (PL-3), and the API.
fn start(cx: &TestAppContext) -> (Rc<Profile>, Running) {
    let profile = Profile::new();
    write(&profile, PLUGIN, MANIFEST, STRINGS, MAIN);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.update(|window, cx| window.simulate_next_frame(cx));
    running.settle();
    settle_until(&running, "registered", || {
        running.app.registry.plugin(PLUGIN).is_some()
    });
    (profile, running)
}

/// Runs a command of the plugin as the person does; a toggle of a window waits until the window is open or hidden.
fn run(running: &Running, command: &str) {
    let toggled =
        command
            .split_once(".toggle")
            .map(|(plugin, rest)| match rest.strip_prefix('-') {
                Some(window) => format!("{plugin}.{window}"),
                None => format!("{plugin}.table"),
            });
    let was = toggled.as_deref().map(|window| is_open(running, window));
    running.execute(command, Vec::<Argument>::new());
    running.settle();
    if let (Some(window), Some(was)) = (toggled, was) {
        settle_until(running, "toggled", || is_open(running, &window) != was);
    }
}

fn is_open(running: &Running, window: &str) -> bool {
    let cx = running.cx.borrow();
    cx.read(|cx| {
        running
            .app
            .main_window
            .read(cx)
            .is_tool_window_open(window, cx)
            == Some(true)
    })
}

/// The rows of a table as the window draws them, without its titles: the label of each, `*` after the selected one.
fn drawn_rows(running: &Running, window: &str) -> Vec<String> {
    running.update(|window_of_app, _| {
        if window_of_app
            .try_find(tool_window_element_id(window))
            .is_none()
        {
            return Vec::new();
        }
        let rows = window_of_app
            .within(tool_window_element_id(window))
            .find_all_by_role(Role::Row);
        rows.into_iter()
            .filter(|row| {
                row.visible() && row.path().last() != Some(&webcyclone_ui::TABLE_HEADER_ID.into())
            })
            .map(|row| {
                let selected = if row.selected() == Some(true) {
                    "*"
                } else {
                    ""
                };
                format!("{}{selected}", row.label().unwrap_or_default())
            })
            .collect()
    })
}

/// The rows of a tool window as the window draws them: the label of each row with the role, `*` after the selected
/// one.
fn drawn(running: &Running, window: &str, role: Role) -> Vec<String> {
    running.update(|window_of_app, _| {
        if window_of_app
            .try_find(tool_window_element_id(window))
            .is_none()
        {
            return Vec::new();
        }
        let rows = window_of_app
            .within(tool_window_element_id(window))
            .find_all_by_role(role);
        rows.into_iter()
            .filter(|row| row.visible() && row.label().is_some())
            .map(|row| {
                let selected = if row.selected() == Some(true) {
                    "*"
                } else {
                    ""
                };
                format!("{}{selected}", row.label().unwrap_or_default())
            })
            .collect()
    })
}

/// The rows of the table of the window as text: the texts of the cells, as the window says them.
fn rows_said(read: &Value) -> Vec<String> {
    let selected = read["selected"].as_str();
    let rows = read["rows"].as_array().cloned().unwrap_or_default();
    rows.iter()
        .map(|row| {
            let cells = row["cells"].as_array().unwrap();
            let texts: Vec<&str> = cells
                .iter()
                .filter_map(|cell| cell["text"].as_str())
                .collect();
            let mark = if row["id"].as_str() == selected {
                "*"
            } else {
                ""
            };
            format!("{}{mark}", texts.join(", "))
        })
        .collect()
}

/// The labels of the elements of a read, `*` after the selected one.
fn labels_said(read: &Value) -> Vec<String> {
    let selected = read["selected"].as_str();
    let elements = read["elements"].as_array().cloned().unwrap_or_default();
    elements
        .iter()
        .map(|element| {
            let mark = if element["id"].as_str() == selected {
                "*"
            } else {
                ""
            };
            format!("{}{mark}", element["label"].as_str().unwrap())
        })
        .collect()
}

/// AG-2, AG-1, AR-5: the rows of a table are what the window draws — the same texts of the cells, the numbers written
/// as the window writes them, the selection of the person — by each face; a page, an order, and the window that is not
/// open, which is refused with the command that shows it.
#[gpui_kit::test]
fn ag2_ag1_the_rows_of_a_table_are_the_ones_the_window_draws_by_each_face(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let api = api(&profile, &running).with_threads();
    let hidden = api.refused("tool-windows.content", json!({"window": TABLE}));
    assert_eq!(hidden.code, "tool-windows.hidden", "{hidden:?}");
    assert!(
        hidden.fix.contains("`acme.sees.toggle-table`"),
        "{hidden:?}"
    );
    run(&running, "acme.sees.toggle-table");
    settle_until(&running, "the rows drawn", || {
        drawn_rows(&running, TABLE).len() == 3
    });
    let read = api
        .faces("tool-windows.content", json!({"window": TABLE}))
        .unwrap();
    assert_eq!(
        read["columns"],
        json!([
            {"id": "file", "title": "File", "kind": "text", "sortable": false},
            {"id": "lines", "title": "Lines", "kind": "number", "sortable": true},
            {"id": "big", "title": "Big", "kind": "check", "sortable": false},
        ])
    );
    assert_eq!(
        read["rows"][0],
        json!({"id": "src/cart.ts", "cells": [{"text": "src/cart.ts"}, {"text": "1,204"}, {"check": true}]})
    );
    assert_eq!(
        (read["total"].clone(), read["truncated"].clone()),
        (json!(3), json!(0))
    );
    assert_eq!(
        (read["title"].clone(), read["kind"].clone()),
        (json!("Sizes"), json!("table"))
    );
    assert_eq!(rows_said(&read), drawn_rows(&running, TABLE), "{read}");
    // The person selects the second row: the read says so, as the window does.
    running.focus_tool_window(TABLE);
    running.press("down down");
    let read = api
        .faces("tool-windows.content", json!({"window": TABLE}))
        .unwrap();
    let drawn_now = drawn_rows(&running, TABLE);
    assert_eq!(rows_said(&read), drawn_now, "{read}");
    assert!(read["selected"].is_string(), "{read}");
    assert!(
        drawn_now.iter().any(|row| row.ends_with('*')),
        "{drawn_now:?}"
    );
    // A page, and an order the person has not chosen: the window stays as it is.
    let page = api
        .faces(
            "tool-windows.content",
            json!({"window": TABLE, "first": 1, "count": 1, "sort": {"by": "lines", "descending": false}}),
        )
        .unwrap();
    assert_eq!(rows_said(&page), ["src/money.ts, 75"], "{page}");
    assert_eq!(
        (page["first"].clone(), page["truncated"].clone()),
        (json!(1), json!(1))
    );
    assert_eq!(page["sort"], json!({"by": "lines", "descending": false}));
    let unsorted = api
        .faces("tool-windows.content", json!({"window": TABLE}))
        .unwrap();
    assert_eq!(
        unsorted.get("sort"),
        None,
        "the window shows the plugin's own order: {unsorted}"
    );
    let wrong = api.refused(
        "tool-windows.content",
        json!({"window": TABLE, "sort": {"by": "file", "descending": true}}),
    );
    assert_eq!(wrong.code, "tool-windows.wrong-content", "{wrong:?}");
    assert_eq!(
        drawn_rows(&running, TABLE),
        drawn_now,
        "the window draws what it drew"
    );
}

/// AG-2, AR-5: a list, a tree a level at a time, a text and a form are read as the window draws them — a label on one
/// line, a long one cut around its match, the expanded nodes, the values the plugin gave and not the ones the person
/// typed; an empty window says what the person reads; a handler that throws gives its error and the text of the window.
#[gpui_kit::test]
fn ag2_a_list_a_tree_a_text_and_a_form_are_read_as_the_window_draws_them(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let api = api(&profile, &running).with_threads();
    run(&running, "acme.sees.toggle-list");
    settle_until(&running, "the list drawn", || {
        !drawn(&running, LIST, Role::ListItem).is_empty()
    });
    let list = api
        .faces("tool-windows.content", json!({"window": LIST}))
        .unwrap();
    assert_eq!(
        labels_said(&list),
        drawn(&running, LIST, Role::ListItem),
        "{list}"
    );
    let long = list["elements"][1]["label"].as_str().unwrap();
    // 656 units: the last 500, around the match, after a cut.
    assert_eq!(long.encode_utf16().count(), 501, "{long}");
    assert!(long.starts_with('…') && long.ends_with('y'), "{long}");
    let needle = long.find("needle").unwrap();
    let start = long[..needle].encode_utf16().count() as u64;
    assert_eq!(
        list["elements"][1]["matches"],
        json!([{"start": start, "end": start + 6}])
    );
    assert_eq!(list["elements"][2]["label"], json!("two lines"), "one line");
    assert_eq!(list["elements"][0]["check"], json!(true));
    assert_eq!(list["elements"][0]["detail"], json!("first"));
    let page = api
        .faces(
            "tool-windows.content",
            json!({"window": LIST, "first": 2, "count": 5}),
        )
        .unwrap();
    assert_eq!(
        (page["total"].clone(), page["truncated"].clone()),
        (json!(3), json!(0))
    );
    assert_eq!(labels_said(&page), ["two lines"]);

    run(&running, "acme.sees.toggle-tree");
    settle_until(&running, "the tree drawn", || {
        drawn(&running, TREE, Role::TreeItem).len() > 2
    });
    let top = api
        .faces("tool-windows.content", json!({"window": TREE}))
        .unwrap();
    assert_eq!(labels_said(&top), ["Fruits", "Nuts"]);
    assert_eq!(top["elements"][0]["expanded"], json!(true));
    let fruits = api
        .faces(
            "tool-windows.content",
            json!({"window": TREE, "parent": "fruits"}),
        )
        .unwrap();
    assert_eq!(labels_said(&fruits), ["Apple", "Pear"]);
    assert_eq!(fruits["parent"], json!("fruits"));
    let nuts = api
        .faces(
            "tool-windows.content",
            json!({"window": TREE, "parent": "nuts"}),
        )
        .unwrap();
    assert_eq!(
        (nuts["elements"].clone(), nuts.get("message")),
        (json!([]), None),
        "{nuts}"
    );
    // What the window draws: the top level, the children of the expanded nodes under them.
    assert_eq!(
        drawn(&running, TREE, Role::TreeItem),
        ["Fruits", "Apple", "Pear", "Nuts"]
    );
    let not_a_tree = api.refused(
        "tool-windows.content",
        json!({"window": LIST, "parent": "x"}),
    );
    assert_eq!(
        not_a_tree.code, "tool-windows.wrong-content",
        "{not_a_tree:?}"
    );

    run(&running, "acme.sees.toggle-text");
    let text = api
        .faces("tool-windows.content", json!({"window": TEXT}))
        .unwrap();
    assert_eq!(text["lines"], json!(["line one", "line two"]));
    assert_eq!(text["total"], json!(2));

    run(&running, "acme.sees.toggle-form");
    let form = api
        .faces("tool-windows.content", json!({"window": FORM}))
        .unwrap();
    assert_eq!(
        form["form"],
        json!({
            "fields": [
                {"id": "pattern", "label": "Pattern", "description": "What the names have", "required": true,
                 "kind": "text", "value": "TODO", "placeholder": "a word"},
                {"id": "limit", "label": "At most", "required": false, "kind": "number", "value": "3",
                 "min": 1.0, "max": 10.0, "integer": true},
                {"id": "strict", "label": "Strict", "required": false, "kind": "check", "value": "true"},
                {"id": "mode", "label": "Mode", "required": false, "kind": "choice", "value": "b",
                 "choices": [{"value": "a", "label": "All"}, {"value": "b", "label": "Best"}]},
            ],
            "submit": "Apply",
            "command": "acme.sees.apply",
        })
    );
    // What the person types is theirs: the read gives what the plugin put there.
    running.focus_tool_window(FORM);
    running.update(|window, cx| window.input("secret words", cx));
    running.settle();
    let typed = api
        .call("tool-windows.content", json!({"window": FORM}))
        .unwrap();
    assert_eq!(typed["form"]["fields"][0]["value"], json!("TODO"));
    assert!(!typed.to_string().contains("secret words"));

    // Empty, then broken: what the person reads instead of the content.
    run(&running, "acme.sees.toggle-list");
    run(&running, "acme.sees.clear");
    let empty = api
        .faces("tool-windows.content", json!({"window": LIST}))
        .unwrap();
    assert_eq!(
        (empty["elements"].clone(), empty["message"].clone()),
        (json!([]), json!("Nothing to show")),
        "{empty}"
    );
    run(&running, "acme.sees.break");
    let broken = api
        .faces("tool-windows.content", json!({"window": LIST}))
        .unwrap();
    assert_eq!(broken.get("elements"), None, "{broken}");
    assert_eq!(
        broken["plugin_error"]["code"],
        json!("plugin.exception"),
        "{broken}"
    );
    assert!(
        broken["message"]
            .as_str()
            .unwrap()
            .starts_with("Cannot show the content: "),
        "{broken}"
    );
    assert!(
        broken["message"]
            .as_str()
            .unwrap()
            .contains("the list is broken"),
        "{broken}"
    );
    assert_eq!(
        broken["plugin_error"]["source"]["path"],
        json!("src/main.ts"),
        "{broken}"
    );
}

/// AG-6, SEC-1: a window that is no window of a third-party plugin of the project is refused with the nearest ids,
/// one of WebCyclone with `plugin.built-in`, by each face; a parameter out of its range before any handler.
#[gpui_kit::test]
fn ag6_sec1_what_is_no_window_of_a_third_party_plugin_is_refused(cx: &mut TestAppContext) {
    use webcyclone_core::{TrustLevel, api::tool_windows::ToolWindow};
    let (profile, running) = start(cx);
    let api = api(&profile, &running).with_threads();
    let unknown = api.refused("tool-windows.content", json!({"window": "acme.sees.tabel"}));
    assert_eq!(unknown.code, "tool-windows.unknown", "{unknown:?}");
    assert!(
        unknown.fix.contains("acme.sees.table"),
        "the nearest: {unknown:?}"
    );
    let windows = running.app.registry.all::<ToolWindow>();
    let built_in = windows
        .iter()
        .find(|entry| {
            let info = running.app.registry.plugin(entry.plugin.as_str()).unwrap();
            info.trust == TrustLevel::BuiltIn
        })
        .expect("a window of a built-in plugin");
    let refused = api.refused("tool-windows.content", json!({"window": built_in.value.id}));
    assert_eq!(refused.code, "plugin.built-in", "{refused:?}");
    let refused = api.refused("tool-windows.content", json!({"window": TABLE, "count": 0}));
    assert_eq!(refused.code, "control.invalid-params", "{refused:?}");
}

/// AG-2, AG-1: a search source gives its results as Search Everywhere shows them — the bigger rank first, what each
/// opens as data, nothing opened —, by each face; an unknown source with the nearest, one of WebCyclone, nothing typed.
#[gpui_kit::test]
fn ag2_ag1_ag6_the_results_of_a_search_source_and_what_they_open(cx: &mut TestAppContext) {
    use webcyclone_core::{TrustLevel, api::search::SearchSource};
    let (profile, running) = start(cx);
    let api = api(&profile, &running).with_threads();
    let before = running.state();
    let found = api
        .faces("search.results", json!({"source": SOURCE, "text": "build"}))
        .unwrap();
    assert_eq!(
        found,
        json!({
            "source": SOURCE,
            "plugin": PLUGIN,
            "kind": "symbols",
            "results": [
                {"label": "build:prod", "rank": 5, "target": {"kind": "file", "path": "package.json"}},
                {"label": "build", "matches": [{"start": 0, "end": 3}], "detail": "package.json", "rank": 0,
                 "target": {"kind": "location", "path": "package.json",
                            "range": {"start": {"line": 4, "character": 5}, "end": {"line": 4, "character": 10}}}},
                {"label": "rebuild", "rank": 0,
                 "target": {"kind": "command", "command": "acme.sees.notify",
                            "arguments": [{"name": "why", "value": "x"}]}},
            ],
            "ended": true,
        })
    );
    let one = api
        .faces(
            "search.results",
            json!({"source": SOURCE, "text": "build", "limit": 1}),
        )
        .unwrap();
    assert_eq!(one["results"].as_array().unwrap().len(), 1, "{one}");
    assert_eq!(running.state(), before, "nothing opened, run or shown");
    let unknown = api.refused(
        "search.results",
        json!({"source": "acme.sees.fnd", "text": "x"}),
    );
    assert_eq!(unknown.code, "search.unknown", "{unknown:?}");
    assert!(unknown.fix.contains(SOURCE), "the nearest: {unknown:?}");
    let sources = running.app.registry.all::<SearchSource>();
    let built_in = sources.iter().find(|entry| {
        let info = running.app.registry.plugin(entry.plugin.as_str()).unwrap();
        info.trust == TrustLevel::BuiltIn
    });
    if let Some(built_in) = built_in {
        let refused = api.refused(
            "search.results",
            json!({"source": built_in.value.id, "text": "a"}),
        );
        assert_eq!(refused.code, "plugin.built-in", "{refused:?}");
    }
    let nothing = api.refused("search.results", json!({"source": SOURCE, "text": "  "}));
    assert_eq!(nothing.code, "control.invalid-params", "{nothing:?}");
}

/// AG-2, AG-1, AG-6, review B (B3): the notifications about the plugin — its own, with its buttons, and the error of a
/// version of its files WebCyclone showed — with whether each is still on the screen, the latest first: the history,
/// not only what is shown; a notification of WebCyclone about something else is not there; a built-in plugin and an
/// unknown one are refused.
#[gpui_kit::test]
fn ag2_ag1_ag6_the_notifications_about_a_plugin_and_their_history(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let api = api(&profile, &running).with_threads();
    let none = api
        .faces("notifications.list", json!({"plugin": PLUGIN}))
        .unwrap();
    assert_eq!(none, json!({"notifications": [], "truncated": 0}));
    run(&running, "acme.sees.notify");
    settle_until(&running, "shown", || {
        !running.app.services.notifications.shown("en").is_empty()
    });
    let shown = api.faces("notifications.list", json!({})).unwrap();
    let first = &shown["notifications"][0];
    assert_eq!(
        (
            first["by"].clone(),
            first["id"].clone(),
            first["severity"].clone()
        ),
        (json!("plugin"), json!(NOTIFICATION), json!("warning")),
        "{shown}"
    );
    assert_eq!(first["text"], json!("Counted 3 files"));
    assert_eq!(first["shown"], json!(true));
    assert_eq!(first["plugins"], json!([PLUGIN]));
    assert_eq!(
        first["actions"],
        json!([{"title": "Again", "command": "acme.sees.notify"}])
    );
    assert!(first["time"].as_str().unwrap().ends_with('Z'), "{first}");
    run(&running, "acme.sees.unnotify");
    let hidden = api
        .faces("notifications.list", json!({"plugin": PLUGIN}))
        .unwrap();
    assert_eq!(
        hidden["notifications"][0]["shown"],
        json!(false),
        "the history: {hidden}"
    );
    // A version that does not convert: WebCyclone tells the person; when the next one loads, it takes it back.
    let main = profile.plugins().join(PLUGIN).join("src/main.ts");
    std::fs::write(&main, format!("{MAIN}\nconst broken = ;\n")).unwrap();
    let _ = crate::control_actions::wait(&running, running.app.plugins.reload(PLUGIN));
    settle_until(&running, "told", || !running.app.plugins.told().is_empty());
    running.settle();
    let told = api
        .faces("notifications.list", json!({"plugin": PLUGIN}))
        .unwrap();
    let error = told["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["by"] == "webcyclone")
        .cloned()
        .unwrap_or_else(|| panic!("{told}"));
    assert_eq!(
        error["title"],
        json!("Something does not work as it is set up"),
        "{error}"
    );
    assert!(
        error["text"].as_str().unwrap().contains("src/main.ts"),
        "{error}"
    );
    assert_eq!(error["shown"], json!(true), "{error}");
    std::fs::write(&main, MAIN).unwrap();
    let _ = crate::control_actions::wait(&running, running.app.plugins.reload(PLUGIN));
    settle_until(&running, "taken back", || {
        running
            .app
            .plugins
            .told()
            .iter()
            .all(|told| told.taken_back)
    });
    running.settle();
    let back = api
        .faces("notifications.list", json!({"plugin": PLUGIN}))
        .unwrap();
    let error = back["notifications"]
        .as_array()
        .unwrap()
        .iter()
        .find(|one| one["by"] == "webcyclone")
        .cloned()
        .unwrap();
    assert_eq!(error["shown"], json!(false), "{back}");
    // What WebCyclone shows about anything else is not given.
    running
        .app
        .messages
        .not_used(vec![webcyclone_core::ErrorCode::SettingsUnknown.error(
            "settings.toml",
            "the person's file",
            "a key",
            "fix it",
        )]);
    running.settle();
    let all = api
        .faces("notifications.list", json!({"count": 200}))
        .unwrap();
    assert!(!all.to_string().contains("the person's file"), "{all}");
    let built_in = api.refused("notifications.list", json!({"plugin": "editor"}));
    assert_eq!(built_in.code, "plugin.built-in", "{built_in:?}");
    let unknown = api.refused("notifications.list", json!({"plugin": "acme.see"}));
    assert_eq!(unknown.code, "plugin.not-found", "{unknown:?}");
    assert!(unknown.fix.contains(PLUGIN), "{unknown:?}");
}

/// AG-2, AG-1: the item of the status bar of the plugin — its `initial` status before its code runs, what the plugin
/// gives later, hidden —, with the title of the command of a click; the items of WebCyclone are not there.
#[gpui_kit::test]
fn ag2_ag1_the_items_of_the_status_bar_of_a_plugin(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let api = api(&profile, &running).with_threads();
    let initial = api.faces("status-bar.items", json!({})).unwrap();
    assert_eq!(
        initial,
        json!({"items": [{
            "id": ITEM, "plugin": PLUGIN, "side": "right", "order": 5, "visible": true,
            "text": "Not counted", "level": "normal",
            "command": {"id": "acme.sees.count", "title": "Sees: Count Again"},
        }]})
    );
    run(&running, "acme.sees.count");
    settle_until(&running, "counted", || {
        let items = running.app.services.status_items.items("en");
        items.iter().any(|item| item.text == "Counted: 1")
    });
    let counted = api
        .faces("status-bar.items", json!({"plugin": PLUGIN}))
        .unwrap();
    assert_eq!(counted["items"][0]["text"], json!("Counted: 1"));
    assert_eq!(counted["items"][0]["tooltip"], json!("How many times"));
    assert_eq!(counted["items"][0]["level"], json!("warning"));
    run(&running, "acme.sees.hide");
    settle_until(&running, "hidden", || {
        let items = running.app.services.status_items.items("en");
        !items.iter().any(|item| item.id == ITEM)
    });
    let hidden = api.faces("status-bar.items", json!({})).unwrap();
    assert_eq!(
        hidden,
        json!({"items": [{"id": ITEM, "plugin": PLUGIN, "side": "right", "order": 5, "visible": false}]})
    );
    let unknown = api.refused("status-bar.items", json!({"plugin": "acme.nope"}));
    assert_eq!(unknown.code, "plugin.not-found", "{unknown:?}");
}

/// AG-5, SEC-1 (docs/decisions/0102): the code a read makes run is a call of the agent — the handler of the rows of a
/// table and a search source get `control.clipboard` for the clipboard the person allowed — and a handler that does
/// not answer in its limit is refused with its code and the state of the plugin, not a call that hangs (REL-1).
#[gpui_kit::test]
fn ag5_sec1_rel1_the_code_a_read_runs_is_the_agents_and_a_hung_one_is_refused(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let manifest = r#"id = "acme.peek"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[permissions]
clipboard = ["read"]

[[command]]
id = "acme.peek.toggle"
title-key = "name"

[[command]]
id = "acme.peek.toggle-stuck"
title-key = "name"

[[tool-window]]
id = "acme.peek.table"
title-key = "name"
location = "right"
toggle-command = "acme.peek.toggle"
content = { table = { columns = [{ id = "what", title-key = "name", kind = "text" }] } }
open-at-start = false

[[tool-window]]
id = "acme.peek.stuck"
title-key = "name"
location = "bottom"
toggle-command = "acme.peek.toggle-stuck"
content = "text"
open-at-start = false

[[search-source]]
id = "acme.peek.find"
kind = "actions"

[[search-source]]
id = "acme.peek.slow"
kind = "files"
"#;
    let main = r#"import { clipboard, search, toolWindows, type Plugin, type TablePage } from "webcyclone:plugin";
async function peek(): Promise<string> {
  try { return `got ${await clipboard.readText()}`; } catch (error) { return (error as { code: string }).code; }
}
export default {
  commandHandler: {
    run(command) {
      toolWindows.toggle(command === "acme.peek.toggle" ? "acme.peek.table" : "acme.peek.stuck");
    },
  },
  toolWindowHandler: {
    async tableRows(window, sort, first, count): Promise<TablePage> {
      const what = await peek();
      console.log(`rows: ${what}`);
      return { total: 1, first, rows: [{ id: "one", cells: [{ tag: "label", val: { tag: "data", val: what } }] }] };
    },
    text(): string {
      for (;;) {}
    },
  },
  searchHandler: {
    async search(source, query) {
      if (source === "acme.peek.slow") {
        search.add(query.run, [{ label: "first", matches: [], rank: 0, target: { tag: "file", val: "b.ts" } }]);
        await new Promise<void>(() => {});
      }
      const what = await peek();
      console.log(`search: ${what}`);
      search.add(query.run, [{ label: what, matches: [], rank: 0, target: { tag: "file", val: "a.ts" } }]);
    },
  },
} satisfies Plugin;
"#;
    write(&profile, "acme.peek", manifest, "name = \"Peek\"\n", main);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    startup.plugins.decision = Some(std::sync::Arc::new(
        webcyclone_plugin_host::lifecycle::GrantAsked,
    ));
    let running = profile.start_with(startup, cx);
    running.update(|window, cx| {
        cx.write_to_clipboard(gpui_kit::ClipboardItem::new_string("the person's".into()));
        window.simulate_next_frame(cx);
    });
    running.settle();
    settle_until(&running, "registered", || {
        running.app.registry.plugin("acme.peek").is_some()
    });
    let api = api(&profile, &running).with_threads();
    run(&running, "acme.peek.toggle");
    let read = api
        .by(
            Face::Socket,
            "tool-windows.content",
            json!({"window": "acme.peek.table"}),
        )
        .unwrap();
    assert_eq!(
        read["rows"][0]["cells"][0]["text"],
        json!("control.clipboard"),
        "{read}"
    );
    let found = api
        .by(
            Face::Ctl,
            "search.results",
            json!({"source": "acme.peek.find", "text": "a"}),
        )
        .unwrap();
    assert_eq!(
        found["results"][0]["label"],
        json!("control.clipboard"),
        "{found}"
    );
    // A source still searching when the time the agent gave is out: what it added, not ended, no call that hangs.
    let began = std::time::Instant::now();
    let slow = api
        .by(
            Face::Socket,
            "search.results",
            json!({"source": "acme.peek.slow", "text": "a", "seconds": 1}),
        )
        .unwrap();
    assert_eq!(slow["ended"], json!(false), "{slow}");
    assert_eq!(slow["results"][0]["label"], json!("first"), "{slow}");
    assert_eq!(slow.get("plugin_error"), None, "{slow}");
    assert!(
        began.elapsed() < std::time::Duration::from_secs(10),
        "{:?}",
        began.elapsed()
    );
    run(&running, "acme.peek.toggle-stuck");
    let began = std::time::Instant::now();
    let hung = api
        .by(
            Face::Mcp,
            "tool-windows.content",
            json!({"window": "acme.peek.stuck"}),
        )
        .unwrap_err();
    assert_eq!(hung.code, "call.timeout", "{hung:?}");
    assert!(
        hung.message.contains("the plugin is `"),
        "with its state: {hung:?}"
    );
    assert!(
        began.elapsed() < std::time::Duration::from_secs(20),
        "{:?}",
        began.elapsed()
    );
}

/// Writes the plugin `acme.sees` of these tests into the folder of the global plugins of `profile`.
pub fn write_the_plugin(profile: &Profile) {
    write(profile, PLUGIN, MANIFEST, STRINGS, MAIN);
}

/// Calls of every method of this file with `acme.sees`, for the guards of the table.
pub fn reads(api: &Api, running: &Running) -> Vec<(&'static str, Value)> {
    settle_until(running, "registered", || {
        running.app.registry.plugin(PLUGIN).is_some()
    });
    run(running, "acme.sees.toggle-table");
    vec![
        (
            "tool-windows.content",
            api.call("tool-windows.content", json!({"window": TABLE}))
                .unwrap(),
        ),
        (
            "search.results",
            api.call("search.results", json!({"source": SOURCE, "text": "build"}))
                .unwrap(),
        ),
        (
            "notifications.list",
            api.call("notifications.list", json!({})).unwrap(),
        ),
        (
            "status-bar.items",
            api.call("status-bar.items", json!({})).unwrap(),
        ),
    ]
}

/// AG-2, AR-4: reading what the person sees, by every face and of every kind, changes nothing they see — the windows,
/// the focus, the selection and the rows drawn, the notifications on the screen and their history, the status bar,
/// the files of the configuration; a window that is not open stays so.
#[gpui_kit::test]
fn ag2_ar4_reading_what_the_person_sees_changes_nothing(cx: &mut TestAppContext) {
    let (profile, running) = start(cx);
    let api = api(&profile, &running).with_threads();
    run(&running, "acme.sees.toggle-table");
    run(&running, "acme.sees.notify");
    run(&running, "acme.sees.count");
    settle_until(&running, "told", || {
        !running.app.services.notifications.shown("en").is_empty()
            && running
                .app
                .services
                .status_items
                .items("en")
                .iter()
                .any(|item| item.text == "Counted: 1")
    });
    settle_until(&running, "the rows drawn", || {
        drawn_rows(&running, TABLE).len() == 3
    });
    running.focus_tool_window(TABLE);
    running.press("down");
    let before = running.state();
    let rows = drawn_rows(&running, TABLE);
    let history = running.app.services.notifications.past("en");
    let configuration = std::fs::read_dir(profile.settings().parent().unwrap())
        .unwrap()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            Some((path.clone(), std::fs::read(path).ok()?))
        })
        .collect::<Vec<_>>();
    for face in Face::ALL {
        for (method, params) in [
            ("tool-windows.content", json!({"window": TABLE})),
            (
                "tool-windows.content",
                json!({"window": TABLE, "sort": {"by": "lines", "descending": true}}),
            ),
            ("tool-windows.content", json!({"window": LIST})),
            ("search.results", json!({"source": SOURCE, "text": "build"})),
            ("notifications.list", json!({})),
            ("status-bar.items", json!({})),
        ] {
            let _ = api.by(face, method, params);
        }
    }
    running.settle();
    assert_eq!(running.state(), before);
    assert_eq!(drawn_rows(&running, TABLE), rows);
    assert!(
        !is_open(&running, LIST),
        "a window that was not open stays so"
    );
    let after = running.app.services.notifications.past("en");
    assert_eq!(after, history, "nothing shown, hidden or told");
    let again: Vec<_> = std::fs::read_dir(profile.settings().parent().unwrap())
        .unwrap()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            Some((path.clone(), std::fs::read(path).ok()?))
        })
        .collect();
    assert_eq!(again, configuration, "no file of the configuration written");
}

/// AG-5, AG-6: a plugin that waits for the person's answer about its permissions has no window and no source yet —
/// their reads are refused as its command is, with what it asks for and who answers — and the question that waits on
/// the person's screen is among the notifications about it.
#[gpui_kit::test]
fn ag5_ag6_a_plugin_that_waits_for_permissions_is_refused_and_its_question_is_read(
    cx: &mut TestAppContext,
) {
    let profile = Profile::new();
    let manifest = r#"id = "acme.asks"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"

[permissions]
files = { read = ["project"] }

[[command]]
id = "acme.asks.toggle"
title-key = "name"

[[tool-window]]
id = "acme.asks.list"
title-key = "name"
location = "right"
toggle-command = "acme.asks.toggle"
content = "list"
open-at-start = true

[[search-source]]
id = "acme.asks.find"
kind = "files"
"#;
    let main = r#"import { type Plugin } from "webcyclone:plugin";
export default {
  toolWindowHandler: { listItems() { return []; } },
  searchHandler: { search() {} },
} satisfies Plugin;
"#;
    write(&profile, "acme.asks", manifest, "name = \"Asks\"\n", main);
    let mut startup = profile.startup();
    startup.plugins.cache = Some(cache());
    let running = profile.start_with(startup, cx);
    running.update(|window, cx| window.simulate_next_frame(cx));
    settle_until(&running, "asking", || {
        running.app.plugins.statuses().iter().any(|status| {
            status.id == "acme.asks"
                && status.state
                    == webcyclone_plugin_host::lifecycle::PluginState::WaitsForPermissions
        })
    });
    let api = api(&profile, &running).with_threads();
    for (method, params) in [
        ("tool-windows.content", json!({"window": "acme.asks.list"})),
        (
            "search.results",
            json!({"source": "acme.asks.find", "text": "a"}),
        ),
    ] {
        let refused = api.refused(method, params);
        assert_eq!(refused.code, "plugin.not-now", "{method}: {refused:?}");
        assert!(
            refused.message.contains("waits for the person to answer"),
            "{method}: {refused:?}"
        );
        assert!(
            refused.fix.contains("Read the files of the project"),
            "{method}: {refused:?}"
        );
    }
    settle_until(&running, "the question shown", || {
        let shown = running.app.services.notifications.shown("en");
        shown.iter().any(|shown| shown.id == "app.plugins-ask")
    });
    let asked = api
        .faces("notifications.list", json!({"plugin": "acme.asks"}))
        .unwrap();
    let question = &asked["notifications"][0];
    assert_eq!(
        (
            question["by"].clone(),
            question["id"].clone(),
            question["shown"].clone()
        ),
        (json!("webcyclone"), json!("app.plugins-ask"), json!(true)),
        "{asked}"
    );
    assert!(
        question["text"].as_str().unwrap().contains("(acme.asks)"),
        "{asked}"
    );
    assert_eq!(
        question["actions"][0]["command"],
        json!("app.plugin-permissions")
    );
}
