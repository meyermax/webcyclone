# `tool-windows`: service

A service: the code of the plugin calls it as `toolWindows` of the module `webcyclone:plugin`. Contract 0.4.2. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "tool windows": panels around the editor. The plugin describes the content with data, the core draws it: a tree, a list, a text, a table or a form. A built-in plugin may draw a window itself (`native`).

The core asks for the content when it has to show it, and for a tree one level at a time, so a project with 100 thousand files costs as much as the part of it that is expanded. When the content changes, the plugin calls `refresh` and the core asks again.

**Check it:** `tool-windows.content` of the control API reads what the window shows after `refresh`, `select` and `show`.

## In the code

```ts
import { toolWindows } from "webcyclone:plugin";

toolWindows.refresh(window, parent);
toolWindows.show(window, focus);
toolWindows.toggle(window);
toolWindows.select(window, node);
```

## Functions

### `toolWindows.refresh`

```ts
refresh(window: string, parent: string | undefined): void;
```

Says that the content changed, so the core has to ask for it again. `parent` limits the change to the children of one tree node; absent means the whole window: the rows of a table in sight, the fields of a form. Returns without waiting. The core joins repeated calls and asks for nothing while the window is hidden. Only a tree has parents, and a `native` window has no content to ask for (`tool-windows.wrong-content`).

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`, `tool-windows.wrong-content`.

### `toolWindows.show`

```ts
show(window: string, focus: boolean): void;
```

Shows the window and, with `focus`, moves the focus to it. Returns without waiting. A third-party plugin moves the focus only while a person waits for it, 5 s after they started a command of the plugin or did something in its window; otherwise the window is shown and the focus stays where it is.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

### `toolWindows.toggle`

```ts
toggle(window: string): void;
```

Shows the window and moves the focus to it; hides it if it already has the focus. Returns without waiting. The focus of a window of a third-party plugin as with `show`.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

### `toolWindows.select`

```ts
select(window: string, node: string): void;
```

Selects a tree node or a list item by its id and scrolls it into sight, the nodes above it expanded, as when the user moves the selection there; the focus stays where it is and the plugin is not told `selected`: it chose the node itself. A node that the core has not got yet, such as a child it is still asking for, is selected when it comes, unless the user selects another one first. The last call wins. Returns without waiting. Only a tree, a list or a table has nodes: a row of a table is selected by its id (`tool-windows.wrong-content`).

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`, `tool-windows.wrong-content`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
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

The smallest plugin that uses `tool-windows` and does something a person sees: every file of its folder, [`examples/tool-windows`](../examples/tool-windows/). A plugin is a folder named by its id, here `author.clock-window`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Shows its window from code: "Clock: Show" shows the window "Clock" with the focus and makes the core ask for its text
# again, which says how many times it was shown.
id = "author.clock-window"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "author.clock-window.show"
title-key = "commands.show"

[[command]]
id = "author.clock-window.toggle"
title-key = "commands.toggle"

[[tool-window]]
id = "author.clock-window.window"
title-key = "windows.clock"
location = "right"
toggle-command = "author.clock-window.toggle"
content = "text"
open-at-start = false
```

### `src/main.ts`

```ts
// `show` and `toggle` place the window; `refresh` says that its content changed, so the core asks `text` again.
import { toolWindows, type Plugin } from "webcyclone:plugin";

const WINDOW = "author.clock-window.window";
let shown = 0;

export default {
  commandHandler: {
    run(command) {
      if (command === "author.clock-window.show") {
        shown += 1;
        toolWindows.show(WINDOW, true);
        toolWindows.refresh(WINDOW, undefined);
      } else if (command === "author.clock-window.toggle") {
        toolWindows.toggle(WINDOW);
      }
    },
  },
  toolWindowHandler: {
    text() {
      return `Shown ${shown} times`;
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Clock"

[commands]
show = "Clock: Show"
toggle = "Clock: Toggle Window"

[windows]
clock = "Clock"
```

