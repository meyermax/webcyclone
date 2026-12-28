# `language-handler`: handler

A handler: the code of the plugin implements it as `languageHandler` of its default export, and the core calls it. Contract 0.4.3. <!-- Generated from the contract of plugins; do not edit. -->

## What it is

What a plugin with a `language-provider` implements: the functions of the features of its providers; it answers the other ones with an error. `provider` is the id of the contribution.

The limit is 5 s for what is asked while the user types (`complete`, `resolve-completion`, `hover`, `signatures`, `document-symbols`) and 30 s for the rest: where the user asked and waits, and the marks of the lines, which are asked after a pause.

## In the code

```ts
import { type Plugin } from "webcyclone:plugin";

export default {
  languageHandler: {
    async codeActions(provider, document, range, kind) {
      // …
    },
    async resolveCodeAction(provider, document, data) {
      // …
    },
  },
} satisfies Plugin;
```

A method may return its value or a promise of it. It ends with an error when it throws: an `ApiError` it makes, or anything else as `plugin.exception` with the place in the source. A method the plugin does not have is `plugin.missing-handler` when the core needs it.

## Functions

### `codeActions`

```ts
codeActions?(provider: string, document: Document, range: Range, kind: CodeActionKind | undefined): Promise<CodeAction[]> | CodeAction[];
```

What can be done about the range; `kind` limits it to one kind.

### `resolveCodeAction`

```ts
resolveCodeAction?(provider: string, document: Document, data: string): Promise<DocumentEdits[]> | DocumentEdits[];
```

The edits of an action of the last answer to `code-actions`. The core applies them. Empty if the provider did it all with `documents.apply`.

## Types

From `webcyclone.d.ts` of the SDK, in the module `webcyclone:plugin`: import a type with `import { type Name } from "webcyclone:plugin";`. Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

```ts
export interface CodeAction {
  /** In the language of the provider. */
  title: string;
  kind: CodeActionKind;
  /** The one that is suggested for the problem. */
  preferred: boolean;
  /** Of the provider, for `resolve-code-action`. */
  data: string;
}

export type CodeActionKind = "quick-fix" | "refactoring" | "organize-imports" | "source";

/** An open file. */
export interface Document {
  path: string;
  language: string;
  /**
   * Grows with every change of the text. A path never gets the same version twice while the
   * application runs, also when the file is closed and opened again.
   */
  version: number;
  /** How the file is indented: what `.editorconfig` and the settings say. */
  indentation: Indentation;
}

/**
 * The edits of one file. All ranges are in the same text, the one before the edits; the edits do not
 * overlap. Insertions at the same position are made in the order of the list, and before a replacement
 * that starts there.
 */
export interface DocumentEdits {
  path: string;
  /**
   * The version of the open document the ranges belong to: if it is another one by now or the file is
   * not open any more, the edits are refused (`documents.stale`). Absent when they belong to the text
   * on the disk: if the file is open and has changes that are not saved, the edits are refused too.
   */
  version?: number;
  edits: TextEdit[];
}

export interface Indentation {
  /** Columns. */
  size: number;
  tabs: boolean;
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

/** A place in a file of a plugin. */
export interface SourcePlace {
  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
  path: string;
  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
  position: Position;
}

/**
 * A replacement of a range; an empty range is an insertion, an empty text a deletion. Where the core
 * makes an edit, the line breaks of the new text, whatever they are, become the ones of the file.
 */
export interface TextEdit {
  range: Range;
  newText: string;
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

The smallest plugin that uses `language-handler` and does something a person sees: every file of its folder, [`examples/language-handler`](../examples/language-handler/). A plugin is a folder named by its id, here `author.spelling`, among the plugins of WebCyclone: `plugins.create` of the control API makes one, or copy these files into it. Its comments say what it does and how to see it.

### `plugin.toml`

```toml
# A quick fix: in a Markdown document "teh" is a warning, and Alt+Enter on it offers "Replace with 'the'", which the
# core applies. The fix changes the file, so the plugin asks to write the files of the project.
id = "author.spelling"
name-key = "name"
version = "0.1.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[permissions]
files = { read = ["project"], write = ["project"] }

[[language-provider]]
id = "author.spelling.checks"
languages = ["markdown"]
features = ["code-actions"]

[[document-listener]]
languages = ["markdown"]
```

### `src/main.ts`

```ts
// The listener publishes the warnings; `codeActions` offers a fix for a range, `resolveCodeAction` gives its edits
// for the `data` the action had.
import { diagnostics, documents, type Diagnostic, type Plugin, type Range } from "webcyclone:plugin";

const PROVIDER = "author.spelling.checks";

function typos(text: string): Range[] {
  const found: Range[] = [];
  text.split("\n").forEach((line, index) => {
    for (let at = line.indexOf("teh"); at >= 0; at = line.indexOf("teh", at + 3)) {
      found.push({ start: { line: index, character: at }, end: { line: index, character: at + 3 } });
    }
  });
  return found;
}

function check(path: string) {
  const text = documents.text(path);
  if (text === undefined) {
    return;
  }
  const found: Diagnostic[] = typos(text.text).map((range) => ({
    range,
    severity: "warning",
    message: "Did you mean 'the'?",
    tags: [],
    related: [],
  }));
  diagnostics.publish(PROVIDER, path, text.version, found);
}

export default {
  documentHandler: {
    event(event) {
      if (event.tag === "opened") {
        check(event.val.path);
      } else if (event.tag === "changed") {
        check(event.val.path);
      } else if (event.tag === "lost") {
        // Some events did not come, such as the one that woke the plugin and did not wait until it was loaded.
        const open = documents.openDocuments().filter((document) => document.language === "markdown");
        open.forEach((document) => check(document.path));
      }
    },
  },
  languageHandler: {
    codeActions(provider, document, range) {
      const text = documents.text(document.path);
      if (text === undefined || text.version !== document.version) {
        return [];
      }
      const typo = typos(text.text).find((found) => found.start.line === range.start.line);
      if (typo === undefined) {
        return [];
      }
      return [{ title: "Replace with 'the'", kind: "quick-fix", preferred: true, data: JSON.stringify(typo) }];
    },
    resolveCodeAction(provider, document, data) {
      const range: Range = JSON.parse(data);
      return [{ path: document.path, version: document.version, edits: [{ range, newText: "the" }] }];
    },
  },
} satisfies Plugin;
```

### `strings/en.toml`

```toml
name = "Spelling"
```

A person allows what `[permissions]` asks for, in WebCyclone; an agent cannot. Until a person answers, the plugin is not loaded: `plugins.list` of the control API gives it `"state": "waits-for-permissions"` and `"asking": true`. A call without the permission throws `permissions.not-granted`, except a function that does not throw: it leaves out what the plugin may not read.

