# `tool-window-handler`: handler

A handler: the code of the plugin implements it as `toolWindowHandler` of its default export, and the core calls it. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What a plugin with tool windows implements. The core calls the function of the content kind of the window, the key `content` of its `[[tool-window]]` in `plugin.toml`; a plugin answers the other ones with an error. A plugin whose windows are all `native` needs none.

- `content = "tree"`: `tree-children`, a level at a time.
- `content = "list"`: `list-items`.
- `content = "text"`: `text`.
- `content = { table = { columns = [{ id = "name", title-key = "columns.name", kind = "text" }, { id = "size", title-key = "columns.size", kind = "number", sortable = true }] } }`: `table-rows`, whose rows have a cell for each column in the order of `columns`, of the kind of the column: `{ tag: "label", val: … }` for `text`, `{ tag: "number", val: … }`, `{ tag: "check", val: … }`, `{ tag: "icon", val: … }`.
- `content = "form"`: `form`.

Each kind may get `event`: what the person did in the window.

**Check it:** `tool-windows.content` of the control API asks these functions as the window does and answers what it would draw.

## In the code

```ts
import { type Plugin } from "webcyclone:plugin";

export default {
  toolWindowHandler: {
    async treeChildren(window, parent) {
      // …
    },
    async listItems(window) {
      // …
    },
    async text(window) {
      // …
    },
    async tableRows(window, sort, first, count) {
      // …
    },
    async form(window) {
      // …
    },
    async event(window, event) {
      // …
    },
  },
} satisfies Plugin;
```

A method may return its value or a promise of it. It ends with an error when it throws: an `ApiError` it makes, or anything else as `plugin.exception` with the place in the source. A method the plugin does not have is `plugin.missing-handler` when the core needs it.

## Functions

### `treeChildren`

```ts
treeChildren?(window: string, parent: string | undefined): Promise<TreeNode[]> | TreeNode[];
```

The children of a tree node in the order they are shown; without `parent` the top level. The limit is 5 s.

### `listItems`

```ts
listItems?(window: string): Promise<ListItem[]> | ListItem[];
```

The items of a list in the order they are shown. The limit is 5 s.

### `text`

```ts
text?(window: string): Promise<string> | string;
```

The text of the window; 100 000 lines are shown, and 5000 characters of a line. The limit is 5 s.

### `tableRows`

```ts
tableRows?(window: string, sort: TableSort | undefined, first: number, count: number): Promise<TablePage> | TablePage;
```

At most `count` rows of a table from the row `first` on, counted from zero, in the order of `sort`, absent: the plugin's own. The core asks for the pages around the rows in sight, again after `refresh` and when the user sorts, and drops answers for an order that is not the current one. The limit is 5 s. Added in 0.4.

### `form`

```ts
form?(window: string): Promise<FormContent> | FormContent;
```

The fields of a form, with their values. The core asks when the window is shown and after `refresh`; what the user typed meanwhile stays where the field is the same. The limit is 5 s. Added in 0.4.

### `event`

```ts
event?(window: string, event: ToolWindowEvent): Promise<void> | void;
```

Event: the user did something in the window. The limit is 50 ms: start a command for anything longer.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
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

/**
 * An error that a person or an agent can act on. A service throws it; a handler throws it to end
 * with an error. Anything else a handler throws ends it with the error `plugin.exception` and the place
 * in the source.
 */
export class ApiError extends Error {
  constructor(error: { code: string; message: string; place?: string; expected?: string; fix?: string; source?: SourcePlace });
  /**
   * Stable identifier of the kind of error, `<area>.<reason>`: `commands.unknown`. Every code of WebCyclone,
   * with what to do about it, is on the page `errors.md` of the documentation for agents (`docs.get`).
   */
  readonly code: string;
  /** Where it happened: `plugin themes, command themes.toggle`. */
  readonly place: string;
  /** What was expected instead. */
  readonly expected: string;
  /** How to fix it. */
  readonly fix: string;
  /**
   * Where in the files of a third-party plugin, so that the IDE opens it and lists it among the problems:
   * the line of `plugin.toml` with the mistake, the place in TypeScript that does not parse, the frame of
   * the plugin's code that threw. Absent for anything else, such as every error of a built-in plugin.
   */
  readonly source?: SourcePlace;
}
```

## Example

The smallest plugin that uses `tool-window-handler` and does something a person sees: every file of its folder, [`examples/tool-window-handler`](../examples/tool-window-handler/). A plugin is a folder named by its id, here `author.fruits`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A tree in a tool window on the left: "Fruits" with "Apple" and "Pear" under it. The core asks for one level at a
# time; double-clicking a fruit or pressing Enter on it says "You chose apple".
id = "author.fruits"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.fruits.toggle"
title-key = "commands.toggle"

[[tool-window]]
id = "author.fruits.tree"
title-key = "windows.tree"
location = "left"
toggle-command = "author.fruits.toggle"
content = "tree"
open-at-start = true

[[notification]]
id = "author.fruits.chosen"
severity = "information"
text-key = "notifications.chosen"
```

### `src/main.ts`

```ts
// `treeChildren` gives the nodes under `parent`, the top level without it; `event` hears what the person did.
import { notifications, toolWindows, type Plugin, type TreeNode } from "webcyclone:plugin";

function node(id: string, label: string, expandable: boolean): TreeNode {
  return { id, label: { tag: "data", val: label }, matches: [], expandable, expanded: expandable, busy: false };
}

export default {
  toolWindowHandler: {
    treeChildren(window, parent) {
      if (parent === undefined) {
        return [node("fruits", "Fruits", true)];
      }
      return parent === "fruits" ? [node("apple", "Apple", false), node("pear", "Pear", false)] : [];
    },
    event(window, event) {
      if (event.tag === "activated" && event.val !== "fruits") {
        notifications.show("author.fruits.chosen", [{ name: "fruit", value: event.val }]);
      }
    },
  },
  commandHandler: {
    run(command) {
      if (command === "author.fruits.toggle") {
        toolWindows.toggle("author.fruits.tree");
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Fruits"

[commands]
toggle = "Fruits: Toggle Window"

[windows]
tree = "Fruits"

[notifications]
chosen = "You chose %{fruit}"
```

