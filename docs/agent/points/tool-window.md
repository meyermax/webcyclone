# `tool-window`: contribution

A contribution: an array of tables `[[tool-window]]` in the `plugin.toml` of a plugin, one table per entry. What a person sees of it the core draws; code of the plugin runs only where a handler is named below. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "tool windows": panels around the editor. The plugin describes the content with data, the core draws it: a tree, a list, a text, a table or a form. A built-in plugin may draw a window itself (`native`).

The core asks for the content when it has to show it, and for a tree one level at a time, so a project with 100 thousand files costs as much as the part of it that is expanded. When the content changes, the plugin calls `refresh` and the core asks again.

**Check it:** `tool-windows.content` of the control API reads what the window shows the person.

## `[[tool-window]]` in `plugin.toml`

The keys of one entry; a key that is not here is an error (`manifest.unknown-key`). A text that a person reads is a key of `strings/en.toml` (`title-key = "commands.hello"` is `[commands]` with `hello = "…"`), never the text itself.

- `id` (string, required): The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.
- `title-key` (string, required): Key of the title in the string resources.
- `location` (one of `"left"`, `"right"`, `"bottom"`, required): Where the window is placed until the user moves it.

  A side of the main window. Called `location` until 0.4.
- `icon` (one of `{ file = … }`, `"directory"`, `{ symbol = … }`, `{ severity = … }`, `{ action = … }`, `{ picture = … }`): For the button of the window; absent means the title.

  What an icon stands for. Which picture it is, the core decides.
  - `file = …` (string): The type of a file. The payload is its name or its path.
  - `symbol = …` (one of `"file"`, `"directory"`, `"module"`, `"class"`, `"interface"`, `"type-alias"`, `"enum"`, `"enum-member"`, `"function"`, `"method"`, `"constructor"`, `"property"`, `"variable"`, `"constant"`, `"type-parameter"`, `"keyword"`, `"text"`): What a name stands for. It decides the icon.

    `text`: Everything else.
  - `severity = …` (one of `"error"`, `"warning"`, `"information"`, `"hint"`): `hint`: Not shown among the problems, only in the editor.
  - `action = …` (one of `"project"`, `"structure"`, `"problems"`, `"find"`, `"search"`, `"settings"`, `"refresh"`, `"expand-all"`, `"collapse-all"`, `"previous"`, `"next"`, `"close"`, `"run"`, `"stop"`, `"branch"`, `"tag"`, `"stash"`, `"package"`, `"script"`, `"terminal"`, `"commit"`, `"history"`, `"plugin"`, `"sleeping"`, `"disabled"`, `"locked"`, `"draft"`, `"frozen"`, `"add"`, `"locate"`): What a tool window or a button is for.

    `find`: What was found, such as the usages of a name.

    `run`: Starts something, such as a script.

    `stop`: Ends what runs.

    `branch`: A branch of a version control system.

    `stash`: Changes put aside.

    `package`: A package, such as one with a `package.json`.

    `script`: A script, such as one of `package.json`.

    `terminal`: A terminal, where the user types commands and programs run.

    `commit`: A commit of a version control system, and the window where one is made.

    `history`: The history of a version control system: its commits, as a log shows them.

    `plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.

    `sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.

    `disabled`: Turned off by a person.

    `locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.

    `draft`: Changes as its sources do, such as a plugin that runs from its sources.

    `frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.

    `add`: Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.

    `locate`: Shows where something is, such as the file of the editor in a tree.
  - `picture = …` (string): A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`. Added in 0.4.3.
- `toggle-command` (string, required): The command that shows and hides the window: the plugin contributes it too, without required parameters. The button of the window runs it, so the button, a shortcut and Find Action are the same; usually it calls `toggle`.
- `content` (one of `"tree"`, `"list"`, `"text"`, `{ table = … }`, `"form"`, `{ native = … }`, required): What the window shows and which function of `tool-window-handler` the core calls for it.
  - `table = …` (table): `table-rows`. Added in 0.4.
    - `columns` (array of tables): At least one, the ids unique in the table (`tool-windows.invalid-table`).
      - `id` (string, required): Unique in the table, such as `file`; `table-sort.by` and `check-change.cell` name it.
      - `title-key` (string, required): Key of the title in the string resources.
      - `kind` (one of `"text"`, `"number"`, `"check"`, `"icon"`, required): What the cells of a column are. A cell of another kind is shown empty.

        `number`: Aligned to the right.

        `check`: A check box: the user checks it at once, and the plugin is told (`tool-window-event.checked`).

        `icon`: An icon, such as the state of something. Added in 0.4.
      - `width` (integer): In logical pixels; absent: the core decides. The user changes it.
      - `sortable` (boolean): A click on the title sorts the rows by the column: the core asks the plugin for the rows in that order.
  - `native = …` (table): None: a built-in plugin draws the window itself. It gives the core the view of the window with the id of the contribution outside of this contract; the core shows it where the window is. `refresh` and `select` do not apply to it (`tool-windows.wrong-content`); `show`, `toggle`, the button and the place are the same as for any window. Built-in plugins only (`contribution.trust`).
    - `key-context` (string): A view with a key context takes the keystrokes before the key bindings while it has the focus: all of them but the ones with `cmd` and the ones of the bindings whose condition has this key, which the core sets while the focus is in the view. So the terminal names `terminal`, and a shell gets Escape, Ctrl+M and the arrows that a global binding would take. The key is not one of the core (`keymap.key-binding.context`, `tool-windows.invalid-key-context`). Absent: the bindings come first, as everywhere.
- `open-at-start` (boolean): Whether it is shown at its first appearance in the project, before the user or the plugin shows it. A window the project had before — its plugin registered again, turned off and on, installed again, the application started again — is shown or hidden as the person left it, hidden when nothing says that.
- `actions` (array of tables): Buttons in the title of the window, in this order. A command that does not exist is not an error: the plugin that owns it may be absent, and the button is not shown. Where the command is not available, the button is inactive. A command with the parameter `element` gets the selected node, see `menus.menu-item.command`.
  - `command` (string, required): A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. Its title is the tooltip of the button.
  - `icon` (one of `{ file = … }`, `"directory"`, `{ symbol = … }`, `{ severity = … }`, `{ action = … }`, `{ picture = … }`, required): What an icon stands for. Which picture it is, the core decides.
    - `file = …` (string): The type of a file. The payload is its name or its path.
    - `symbol = …` (one of `"file"`, `"directory"`, `"module"`, `"class"`, `"interface"`, `"type-alias"`, `"enum"`, `"enum-member"`, `"function"`, `"method"`, `"constructor"`, `"property"`, `"variable"`, `"constant"`, `"type-parameter"`, `"keyword"`, `"text"`): What a name stands for. It decides the icon.

      `text`: Everything else.
    - `severity = …` (one of `"error"`, `"warning"`, `"information"`, `"hint"`): `hint`: Not shown among the problems, only in the editor.
    - `action = …` (one of `"project"`, `"structure"`, `"problems"`, `"find"`, `"search"`, `"settings"`, `"refresh"`, `"expand-all"`, `"collapse-all"`, `"previous"`, `"next"`, `"close"`, `"run"`, `"stop"`, `"branch"`, `"tag"`, `"stash"`, `"package"`, `"script"`, `"terminal"`, `"commit"`, `"history"`, `"plugin"`, `"sleeping"`, `"disabled"`, `"locked"`, `"draft"`, `"frozen"`, `"add"`, `"locate"`): What a tool window or a button is for.

      `find`: What was found, such as the usages of a name.

      `run`: Starts something, such as a script.

      `stop`: Ends what runs.

      `branch`: A branch of a version control system.

      `stash`: Changes put aside.

      `package`: A package, such as one with a `package.json`.

      `script`: A script, such as one of `package.json`.

      `terminal`: A terminal, where the user types commands and programs run.

      `commit`: A commit of a version control system, and the window where one is made.

      `history`: The history of a version control system: its commits, as a log shows them.

      `plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.

      `sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.

      `disabled`: Turned off by a person.

      `locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.

      `draft`: Changes as its sources do, such as a plugin that runs from its sources.

      `frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.

      `add`: Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.

      `locate`: Shows where something is, such as the file of the editor in a tree.
    - `picture = …` (string): A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`. Added in 0.4.3.

The same as the JSON Schema of one entry, which `contract.get` gives as `manifest.schema`, is at the end of this page.

## Its handler: `toolWindowHandler`

The code of the plugin implements `toolWindowHandler` of its default export, the handler [`tool-window-handler`](tool-window-handler.md); these are its functions and types, from `webcyclone.d.ts`.

```ts
treeChildren?(window: string, parent: string | undefined): Promise<TreeNode[]> | TreeNode[];

listItems?(window: string): Promise<ListItem[]> | ListItem[];

text?(window: string): Promise<string> | string;

tableRows?(window: string, sort: TableSort | undefined, first: number, count: number): Promise<TablePage> | TablePage;

form?(window: string): Promise<FormContent> | FormContent;

event?(window: string, event: ToolWindowEvent): Promise<void> | void;

/** What a tool window or a button is for. */
export type ActionIcon = "project" | "structure" | "problems" | "find" | "search" | "settings" | "refresh" | "expand-all" | "collapse-all" | "previous" | "next" | "close" | "run" | "stop" | "branch" | "tag" | "stash" | "package" | "script" | "terminal" | "commit" | "history" | "plugin" | "sleeping" | "disabled" | "locked" | "draft" | "frozen" | "add" | "locate";

/** An icon in a cell and what it means: the tooltip of the icon and what a screen reader says. */
export interface CellIcon {
  icon: Icon;
  label: Label;
}

/** A check box that the user checked or cleared. */
export interface CheckChange {
  /** The id of the tree node, the list item or the row. */
  element: string;
  /** The id of the column of a table; absent for a tree or a list. */
  cell?: string;
  checked: boolean;
}

export interface ChoiceField {
  /** The value of a choice; absent: none is chosen yet. */
  value?: string;
  choices: FieldChoice[];
}

export interface FieldChoice {
  value: string;
  label: Label;
}

/** A field and its value. */
export type FieldKind =
  | { tag: "text"; val: TextField }
  | { tag: "number"; val: NumberField }
  /** A check box, checked or not. */
  | { tag: "check"; val: boolean }
  | { tag: "choice"; val: ChoiceField };

/**
 * Fields that the user fills and a button that runs a command of the plugin with them. The core
 * checks what is required, the numbers and their limits while the user types, and calls the plugin only
 * for the button.
 */
export interface FormContent {
  /** The ids unique in the form (`tool-windows.invalid-form`). At most 100 fields, with at most 1000 choices each. */
  fields: FormField[];
  submit: FormSubmit;
}

export interface FormField {
  /** Unique in the form: the name of the argument of the command. */
  id: string;
  /** Key of the label in the string resources. */
  labelKey: string;
  /** Key of the text under the field. */
  descriptionKey?: string;
  /** The button is inactive while the field is empty. */
  required: boolean;
  kind: FieldKind;
  /**
   * Why the plugin did not take the value, shown under the field in the color of errors: it gives it with
   * the answer to `form` after the command, which calls `refresh`.
   */
  error?: Label;
}

export interface FormSubmit {
  /** Key of the title of the button. */
  titleKey: string;
  /**
   * A command of the plugin with a parameter for each field, named by its id: `text` for a text and a
   * choice, `number` or `integer` for a number, `boolean` for a check box. The button runs it with the
   * values, an empty field without its argument. The core checks the arguments as for any command.
   */
  command: string;
}

/** What an icon stands for. Which picture it is, the core decides. */
export type Icon =
  /** The type of a file. The payload is its name or its path. */
  | { tag: "file"; val: string }
  | { tag: "directory" }
  | { tag: "symbol"; val: SymbolKind }
  | { tag: "severity"; val: Severity }
  | { tag: "action"; val: ActionIcon }
  /**
   * A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host
   * reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of
   * shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no
   * second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.
   * Added in 0.4.3.
   */
  | { tag: "picture"; val: string };

/** What a node of a tree, an item of a list, a cell of a table or a choice says. */
export type Label =
  /**
   * A text of the string resources of the plugin, such as an action or a note: "No package.json in the
   * project", "Checkout".
   */
  | { tag: "message"; val: Message }
  /**
   * Data shown as it is, such as the name of a file or of a branch. Of more than 500 UTF-16 code units a
   * part is shown.
   */
  | { tag: "data"; val: string };

export interface ListItem {
  /** Unique in the window and stable, see `tree-node.id`. */
  id: string;
  /** See `tree-node.label`. */
  label: Label;
  matches: Span[];
  detail?: string;
  icon?: Icon;
  /** See `tree-node.check`. */
  check?: boolean;
}

/**
 * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the
 * argument `name`. The values are data, such as the name of a file or a version: they are shown as
 * they are.
 */
export interface Message {
  key: string;
  arguments: MessageArgument[];
}

export interface MessageArgument {
  name: string;
  value: string;
}

export interface NumberField {
  value?: number;
  min?: number;
  max?: number;
  /** Only whole numbers. */
  integer: boolean;
}

export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

export type Severity = "error" | "warning" | "information" | "hint";

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
}

/**
 * A part of a text of one line, such as a label: UTF-16 code units from the start of it, up to and
 * not including `end`.
 */
export interface Span {
  start: number;
  end: number;
}

/** What a name stands for. It decides the icon. */
export type SymbolKind = "file" | "directory" | "module" | "class" | "interface" | "type-alias" | "enum" | "enum-member" | "function" | "method" | "constructor" | "property" | "variable" | "constant" | "type-parameter" | "keyword" | "text";

export type TableCell =
  | { tag: "label"; val: Label }
  /** Written by the core in the language of the interface. */
  | { tag: "number"; val: number }
  | { tag: "check"; val: boolean }
  /** See `cell-kind.icon`. */
  | { tag: "icon"; val: CellIcon };

/** Some rows of a table: the ones from `first` on, at most the number that was asked for. */
export interface TablePage {
  /** How many rows the table has, in all. */
  total: number;
  /** The index of the first of `rows`, from zero. */
  first: number;
  rows: TableRow[];
}

export interface TableRow {
  /** Unique in the table and stable, see `tree-node.id`: the selection and the events name it. */
  id: string;
  /** One for each column, in the order of the columns. */
  cells: TableCell[];
}

/** The order the user chose. */
export interface TableSort {
  /** The id of a sortable column. */
  by: string;
  descending: boolean;
}

export interface TextField {
  value: string;
  /** Key of the text in the empty field. */
  placeholderKey?: string;
}

/** What the user did in the window. The payload is the id of a tree node or a list item. */
export type ToolWindowEvent =
  /** Expanded a tree node. A notification only: the core asks for the children itself. */
  | { tag: "expanded"; val: string }
  /** Moved the selection to an element. */
  | { tag: "selected"; val: string }
  /** Pressed Enter on an element or double-clicked it. */
  | { tag: "activated"; val: string }
  /** Checked or cleared a check box. Added in 0.4. */
  | { tag: "checked"; val: CheckChange };

export interface TreeNode {
  /**
   * Unique in the window and stable: after `refresh` the core finds the expanded and the
   * selected nodes by their ids.
   */
  id: string;
  /** Of more than 500 UTF-16 code units a part is shown, with the first match in it. */
  label: Label;
  /** The parts of the label that stand out, in order: in the text that is shown. */
  matches: Span[];
  /** Shown after the label: a path, a count, a signature. */
  detail?: string;
  icon?: Icon;
  /** The node may have children. The core asks for them when the user expands the node. */
  expandable: boolean;
  /**
   * The node is shown expanded until the user collapses it. In a window of a third-party plugin some 500 nodes open
   * by themselves; the others the user expands.
   */
  expanded: boolean;
  /** Something is going on, such as a script that runs: the core shows that it is. */
  busy: boolean;
  /**
   * The file or the directory the node stands for, see `documents`: the core shows its status
   * (`vcs`). A directory that it does not name, such as a group of results, has none.
   */
  path?: string;
  /**
   * A check box before the label, checked or not; absent: none. The user checks it at once, and the plugin
   * is told (`tool-window-event.checked`). Added in 0.4.
   */
  check?: boolean;
}
```

## Errors

What the text names: `contribution.foreign-command`, `contribution.trust`, `icons.invalid-picture`, `tool-windows.invalid-key-context`, `tool-windows.invalid-table`, `tool-windows.wrong-content`. What each code means: [errors](../errors.md).

## Example

The smallest plugin that uses `tool-window` and does something a person sees: every file of its folder, [`examples/tool-window`](../examples/tool-window/). A plugin is a folder named by its id, here `author.notes`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A tool window with a list, at the bottom: "Notes: Toggle Window" or its button shows it, with two notes. The core
# draws the list and asks the plugin for its items when it shows it.
id = "author.notes"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.notes.toggle"
title-key = "commands.toggle"

[[tool-window]]
id = "author.notes.list"
title-key = "windows.list"
location = "bottom"
icon = { action = "find" }
toggle-command = "author.notes.toggle"
content = "list"
open-at-start = false
```

### `src/main.ts`

```ts
// The command of the button shows and hides the window; `listItems` gives what the list shows.
import { toolWindows, type ListItem, type Plugin } from "webcyclone:plugin";

const notes: ListItem[] = [
  { id: "milk", label: { tag: "data", val: "Buy milk" }, matches: [] },
  { id: "call", label: { tag: "data", val: "Call Ada" }, matches: [], detail: "today" },
];

export default {
  commandHandler: {
    run(command) {
      if (command === "author.notes.toggle") {
        toolWindows.toggle("author.notes.list");
      }
    },
  },
  toolWindowHandler: {
    listItems(window) {
      return window === "author.notes.list" ? notes : [];
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Notes"

[commands]
toggle = "Notes: Toggle Window"

[windows]
list = "Notes"
```

## JSON Schema of an entry of `[[tool-window]]`

```json
{
  "type": "object",
  "properties": {
    "id": {
      "description": "The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.",
      "type": "string"
    },
    "title-key": {
      "description": "Key of the title in the string resources.",
      "type": "string"
    },
    "location": {
      "description": "Where the window is placed until the user moves it.\n\nA side of the main window. Called `location` until 0.4.",
      "type": "string",
      "enum": [
        "left",
        "right",
        "bottom"
      ]
    },
    "icon": {
      "description": "For the button of the window; absent means the title.\n\nWhat an icon stands for. Which picture it is, the core decides.",
      "oneOf": [
        {
          "description": "The type of a file. The payload is its name or its path.",
          "type": "object",
          "properties": {
            "file": {
              "type": "string"
            }
          },
          "required": [
            "file"
          ],
          "additionalProperties": false
        },
        {
          "const": "directory"
        },
        {
          "type": "object",
          "properties": {
            "symbol": {
              "description": "What a name stands for. It decides the icon.\n\n`text`: Everything else.",
              "type": "string",
              "enum": [
                "file",
                "directory",
                "module",
                "class",
                "interface",
                "type-alias",
                "enum",
                "enum-member",
                "function",
                "method",
                "constructor",
                "property",
                "variable",
                "constant",
                "type-parameter",
                "keyword",
                "text"
              ]
            }
          },
          "required": [
            "symbol"
          ],
          "additionalProperties": false
        },
        {
          "type": "object",
          "properties": {
            "severity": {
              "description": "`hint`: Not shown among the problems, only in the editor.",
              "type": "string",
              "enum": [
                "error",
                "warning",
                "information",
                "hint"
              ]
            }
          },
          "required": [
            "severity"
          ],
          "additionalProperties": false
        },
        {
          "type": "object",
          "properties": {
            "action": {
              "description": "What a tool window or a button is for.\n\n`find`: What was found, such as the usages of a name.\n\n`run`: Starts something, such as a script.\n\n`stop`: Ends what runs.\n\n`branch`: A branch of a version control system.\n\n`stash`: Changes put aside.\n\n`package`: A package, such as one with a `package.json`.\n\n`script`: A script, such as one of `package.json`.\n\n`terminal`: A terminal, where the user types commands and programs run.\n\n`commit`: A commit of a version control system, and the window where one is made.\n\n`history`: The history of a version control system: its commits, as a log shows them.\n\n`plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.\n\n`sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.\n\n`disabled`: Turned off by a person.\n\n`locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.\n\n`draft`: Changes as its sources do, such as a plugin that runs from its sources.\n\n`frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.\n\n`add`: Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.\n\n`locate`: Shows where something is, such as the file of the editor in a tree.",
              "type": "string",
              "enum": [
                "project",
                "structure",
                "problems",
                "find",
                "search",
                "settings",
                "refresh",
                "expand-all",
                "collapse-all",
                "previous",
                "next",
                "close",
                "run",
                "stop",
                "branch",
                "tag",
                "stash",
                "package",
                "script",
                "terminal",
                "commit",
                "history",
                "plugin",
                "sleeping",
                "disabled",
                "locked",
                "draft",
                "frozen",
                "add",
                "locate"
              ]
            }
          },
          "required": [
            "action"
          ],
          "additionalProperties": false
        },
        {
          "description": "A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`. Added in 0.4.3.",
          "type": "object",
          "properties": {
            "picture": {
              "type": "string"
            }
          },
          "required": [
            "picture"
          ],
          "additionalProperties": false
        }
      ]
    },
    "toggle-command": {
      "description": "The command that shows and hides the window: the plugin contributes it too, without required parameters. The button of the window runs it, so the button, a shortcut and Find Action are the same; usually it calls `toggle`.",
      "type": "string"
    },
    "content": {
      "description": "What the window shows and which function of `tool-window-handler` the core calls for it.",
      "oneOf": [
        {
          "description": "`tree-children`",
          "const": "tree"
        },
        {
          "description": "`list-items`",
          "const": "list"
        },
        {
          "description": "`text`",
          "const": "text"
        },
        {
          "description": "`table-rows`. Added in 0.4.",
          "type": "object",
          "properties": {
            "table": {
              "description": "The columns of a table. The rows come from `tool-window-handler.table-rows` in pages, so a table of many thousands of rows costs a frame the rows in sight.",
              "type": "object",
              "properties": {
                "columns": {
                  "description": "At least one, the ids unique in the table (`tool-windows.invalid-table`).",
                  "type": "array",
                  "items": {
                    "type": "object",
                    "properties": {
                      "id": {
                        "description": "Unique in the table, such as `file`; `table-sort.by` and `check-change.cell` name it.",
                        "type": "string"
                      },
                      "title-key": {
                        "description": "Key of the title in the string resources.",
                        "type": "string"
                      },
                      "kind": {
                        "description": "What the cells of a column are. A cell of another kind is shown empty.\n\n`number`: Aligned to the right.\n\n`check`: A check box: the user checks it at once, and the plugin is told (`tool-window-event.checked`).\n\n`icon`: An icon, such as the state of something. Added in 0.4.",
                        "type": "string",
                        "enum": [
                          "text",
                          "number",
                          "check",
                          "icon"
                        ]
                      },
                      "width": {
                        "description": "In logical pixels; absent: the core decides. The user changes it.",
                        "type": "integer",
                        "minimum": 0,
                        "maximum": 4294967295
                      },
                      "sortable": {
                        "description": "A click on the title sorts the rows by the column: the core asks the plugin for the rows in that order.",
                        "type": "boolean"
                      }
                    },
                    "required": [
                      "id",
                      "title-key",
                      "kind"
                    ],
                    "additionalProperties": false
                  }
                }
              },
              "additionalProperties": false
            }
          },
          "required": [
            "table"
          ],
          "additionalProperties": false
        },
        {
          "description": "`form`. Added in 0.4.",
          "const": "form"
        },
        {
          "description": "None: a built-in plugin draws the window itself. It gives the core the view of the window with the id of the contribution outside of this contract; the core shows it where the window is. `refresh` and `select` do not apply to it (`tool-windows.wrong-content`); `show`, `toggle`, the button and the place are the same as for any window. Built-in plugins only (`contribution.trust`).",
          "type": "object",
          "properties": {
            "native": {
              "description": "A window that a built-in plugin draws.",
              "type": "object",
              "properties": {
                "key-context": {
                  "description": "A view with a key context takes the keystrokes before the key bindings while it has the focus: all of them but the ones with `cmd` and the ones of the bindings whose condition has this key, which the core sets while the focus is in the view. So the terminal names `terminal`, and a shell gets Escape, Ctrl+M and the arrows that a global binding would take. The key is not one of the core (`keymap.key-binding.context`, `tool-windows.invalid-key-context`). Absent: the bindings come first, as everywhere.",
                  "type": "string"
                }
              },
              "additionalProperties": false
            }
          },
          "required": [
            "native"
          ],
          "additionalProperties": false
        }
      ]
    },
    "open-at-start": {
      "description": "Whether it is shown at its first appearance in the project, before the user or the plugin shows it. A window the project had before — its plugin registered again, turned off and on, installed again, the application started again — is shown or hidden as the person left it, hidden when nothing says that.",
      "type": "boolean"
    },
    "actions": {
      "description": "Buttons in the title of the window, in this order. A command that does not exist is not an error: the plugin that owns it may be absent, and the button is not shown. Where the command is not available, the button is inactive. A command with the parameter `element` gets the selected node, see `menus.menu-item.command`.",
      "type": "array",
      "items": {
        "description": "A button in the title of a tool window.",
        "type": "object",
        "properties": {
          "command": {
            "description": "A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. Its title is the tooltip of the button.",
            "type": "string"
          },
          "icon": {
            "description": "What an icon stands for. Which picture it is, the core decides.",
            "oneOf": [
              {
                "description": "The type of a file. The payload is its name or its path.",
                "type": "object",
                "properties": {
                  "file": {
                    "type": "string"
                  }
                },
                "required": [
                  "file"
                ],
                "additionalProperties": false
              },
              {
                "const": "directory"
              },
              {
                "type": "object",
                "properties": {
                  "symbol": {
                    "description": "What a name stands for. It decides the icon.\n\n`text`: Everything else.",
                    "type": "string",
                    "enum": [
                      "file",
                      "directory",
                      "module",
                      "class",
                      "interface",
                      "type-alias",
                      "enum",
                      "enum-member",
                      "function",
                      "method",
                      "constructor",
                      "property",
                      "variable",
                      "constant",
                      "type-parameter",
                      "keyword",
                      "text"
                    ]
                  }
                },
                "required": [
                  "symbol"
                ],
                "additionalProperties": false
              },
              {
                "type": "object",
                "properties": {
                  "severity": {
                    "description": "`hint`: Not shown among the problems, only in the editor.",
                    "type": "string",
                    "enum": [
                      "error",
                      "warning",
                      "information",
                      "hint"
                    ]
                  }
                },
                "required": [
                  "severity"
                ],
                "additionalProperties": false
              },
              {
                "type": "object",
                "properties": {
                  "action": {
                    "description": "What a tool window or a button is for.\n\n`find`: What was found, such as the usages of a name.\n\n`run`: Starts something, such as a script.\n\n`stop`: Ends what runs.\n\n`branch`: A branch of a version control system.\n\n`stash`: Changes put aside.\n\n`package`: A package, such as one with a `package.json`.\n\n`script`: A script, such as one of `package.json`.\n\n`terminal`: A terminal, where the user types commands and programs run.\n\n`commit`: A commit of a version control system, and the window where one is made.\n\n`history`: The history of a version control system: its commits, as a log shows them.\n\n`plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.\n\n`sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.\n\n`disabled`: Turned off by a person.\n\n`locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.\n\n`draft`: Changes as its sources do, such as a plugin that runs from its sources.\n\n`frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.\n\n`add`: Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.\n\n`locate`: Shows where something is, such as the file of the editor in a tree.",
                    "type": "string",
                    "enum": [
                      "project",
                      "structure",
                      "problems",
                      "find",
                      "search",
                      "settings",
                      "refresh",
                      "expand-all",
                      "collapse-all",
                      "previous",
                      "next",
                      "close",
                      "run",
                      "stop",
                      "branch",
                      "tag",
                      "stash",
                      "package",
                      "script",
                      "terminal",
                      "commit",
                      "history",
                      "plugin",
                      "sleeping",
                      "disabled",
                      "locked",
                      "draft",
                      "frozen",
                      "add",
                      "locate"
                    ]
                  }
                },
                "required": [
                  "action"
                ],
                "additionalProperties": false
              },
              {
                "description": "A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`. Added in 0.4.3.",
                "type": "object",
                "properties": {
                  "picture": {
                    "type": "string"
                  }
                },
                "required": [
                  "picture"
                ],
                "additionalProperties": false
              }
            ]
          }
        },
        "required": [
          "command",
          "icon"
        ],
        "additionalProperties": false
      }
    }
  },
  "required": [
    "id",
    "title-key",
    "location",
    "toggle-command",
    "content"
  ],
  "additionalProperties": false
}
```

