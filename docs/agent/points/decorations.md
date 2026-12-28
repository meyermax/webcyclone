# `decorations`: service

A service: the code of the plugin calls it as `decorations` of the module `webcyclone:plugin`. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

Extension point "decoration sources": how a plugin marks the text in the editor beyond diagnostics, such as the lines a test covers or a value next to its name. The plugin gives the decorations of a file as data; the core draws them, in the colors of the roles of the current theme, so both themes keep their contrast. Open to third-party plugins.

## In the code

```ts
import { decorations } from "webcyclone:plugin";

decorations.set(source, path, version, decorations);
```

## Functions

### `decorations.set`

```ts
set(source: string, path: string, version: number | undefined, decorations: readonly Decoration[]): void;
```

Replaces everything that the source set for the file; an empty list takes it back. `source` is the id of a decoration source of the plugin; when it is removed, so is what it set. `version` is the one of the open document the ranges belong to; an older one than set before is ignored, and ranges move with the edits made after it. Of more than 10 000 decorations of a file the first ones are kept. Returns at once.

- Permission: none.
- Rule: what the call names is the plugin's own: a contribution of its `plugin.toml`, a number that one of its calls got, its own data.
- Throws `ApiError` when it fails.
- Errors: `permissions.foreign-contribution`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
/** What a tool window or a button is for. */
export type ActionIcon = "project" | "structure" | "problems" | "find" | "search" | "settings" | "refresh" | "expand-all" | "collapse-all" | "previous" | "next" | "close" | "run" | "stop" | "branch" | "tag" | "stash" | "package" | "script" | "terminal" | "commit" | "history" | "plugin" | "sleeping" | "disabled" | "locked" | "draft" | "frozen" | "add" | "locate";

export interface Argument {
  name: string;
  value: Value;
}

/** What a color is used for. */
export type ColorRole = "background" | "foreground" | "muted-foreground" | "border" | "accent" | "accent-foreground" | "focus-border" | "selection" | "caret" | "link" | "panel-background" | "panel-foreground" | "title-bar-background" | "status-bar-background" | "tab-bar-background" | "tab-active-background" | "tab-active-foreground" | "row-hover-background" | "row-selected-background" | "popup-background" | "popup-foreground" | "input-border" | "scrollbar" | "error" | "warning" | "success" | "info" | "muted-background" | "vcs-added" | "vcs-modified" | "vcs-deleted" | "vcs-renamed" | "vcs-untracked" | "vcs-ignored" | "vcs-conflicted" | "graph1" | "graph2" | "graph3" | "graph4" | "graph5" | "graph6" | "graph7" | "graph8" | "terminal-foreground" | "terminal-background" | "terminal-cursor" | "terminal-selection" | "ansi-black" | "ansi-red" | "ansi-green" | "ansi-yellow" | "ansi-blue" | "ansi-magenta" | "ansi-cyan" | "ansi-white" | "ansi-bright-black" | "ansi-bright-red" | "ansi-bright-green" | "ansi-bright-yellow" | "ansi-bright-blue" | "ansi-bright-magenta" | "ansi-bright-cyan" | "ansi-bright-white";

export interface CommandTarget {
  /** The id of the command. */
  command: string;
  arguments: Argument[];
}

export interface Decoration {
  range: Range;
  kind: DecorationKind;
}

export type DecorationKind =
  | { tag: "underline"; val: Underline }
  /** A line through the text. */
  | { tag: "strikethrough" }
  /** The text stands back, as code that is not used. */
  | { tag: "faded" }
  | { tag: "text-color"; val: ColorRole }
  /** Behind the text of the range, up to the end of the text of each line. */
  | { tag: "background"; val: ColorRole }
  /** An icon on the margin of the first line of the range. */
  | { tag: "gutter-icon"; val: GutterIcon }
  /** A mark on the scroll bar at the lines of the range. */
  | { tag: "ruler"; val: ColorRole };

export interface GutterIcon {
  icon: Icon;
  /** Shown when the pointer is over the icon. */
  tooltip?: Message;
  /** Run when the user clicks the icon. */
  command?: CommandTarget;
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

export interface Position {
  line: number;
  /** UTF-16 code units from the start of the line. */
  character: number;
}

/** From `start` up to and not including `end`, which is not before `start`. */
export interface Range {
  start: Position;
  end: Position;
}

export type Severity = "error" | "warning" | "information" | "hint";

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
}

/** What a name stands for. It decides the icon. */
export type SymbolKind = "file" | "directory" | "module" | "class" | "interface" | "type-alias" | "enum" | "enum-member" | "function" | "method" | "constructor" | "property" | "variable" | "constant" | "type-parameter" | "keyword" | "text";

export interface Underline {
  /** Wavy, as under a diagnostic; otherwise straight. */
  wavy: boolean;
  color: ColorRole;
}

/** The value of a setting or of a command argument. */
export type Value =
  | { tag: "boolean"; val: boolean }
  | { tag: "integer"; val: number }
  | { tag: "number"; val: number }
  | { tag: "text"; val: string }
  | { tag: "texts"; val: string[] };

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

The smallest plugin that uses `decorations` and does something a person sees: every file of its folder, [`examples/decorations`](../examples/decorations/). A plugin is a folder named by its id, here `author.underline`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# Marks words in the editor on demand: "Underline: FIXME" underlines every FIXME of the open documents with a wavy
# line in the color of warnings, and marks it on the scroll bar.
id = "author.underline"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"] }

[[decoration-source]]
id = "author.underline.fixme"

[[command]]
id = "author.underline.mark"
title-key = "commands.mark"
```

### `src/main.ts`

```ts
// `decorations.set` replaces what the source set for a file; the ranges move with the edits after its version.
import { decorations, documents, type Decoration, type Plugin } from "webcyclone:plugin";

export default {
  commandHandler: {
    run(command) {
      if (command !== "author.underline.mark") {
        return;
      }
      for (const document of documents.openDocuments()) {
        const text = documents.text(document.path);
        if (text === undefined) {
          continue;
        }
        const found: Decoration[] = [];
        text.text.split("\n").forEach((line, index) => {
          for (let at = line.indexOf("FIXME"); at >= 0; at = line.indexOf("FIXME", at + 5)) {
            const range = { start: { line: index, character: at }, end: { line: index, character: at + 5 } };
            found.push({ range, kind: { tag: "underline", val: { wavy: true, color: "warning" } } });
            found.push({ range, kind: { tag: "ruler", val: "warning" } });
          }
        });
        decorations.set("author.underline.fixme", document.path, text.version, found);
      }
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Underline"

[commands]
mark = "Underline: FIXME"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

