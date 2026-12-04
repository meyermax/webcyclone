// A sample of what the generator of the SDK would write from `crates/plugin_api/wit` (AR-2): the
// mapping proposed by the probe of stage 4, step 1 (TypeScript), on the places the three example
// plugins use. Written by hand from the WIT of contract 0.3.0; not generated, not complete.
//
// Mapping:
// - the world is one module, `webcyclone:plugin`; an interface with functions is a namespace in it,
//   named in camelCase (`tool-windows` → `toolWindows`); types are at the top level of the module;
// - names: functions and fields camelCase, types PascalCase, cases of enums stay kebab-case strings;
// - record → interface; `option<T>` → `T | undefined` (an optional field `x?: T` in a record);
// - enum → union of string literals; variant → union of `{ tag, val }` (the shape of jco);
// - `s64` → `number` (the host refuses a value beyond 2^53); `list<T>` → `T[]`, `readonly` where given;
// - `result<T, api-error>` → returns `T`, throws `ApiError`; `async func` → `Promise`;
// - a handler interface → an interface with optional methods; the entry file exports them as the
//   default export `satisfies Plugin`, so a typo in a name is an error.
// Only what a third-party plugin may use is declared: points that need trust are left out.

declare module "webcyclone:plugin" {
  /** Version of the API these declarations describe (PL-4). */
  export const apiVersion: "0.3.0";

  // errors

  /**
   * An error that a person or an agent can act on (AG-6). Services throw it; a handler throws it to
   * end with an error. Anything else a handler throws becomes `plugin.exception` with the place in
   * the source.
   */
  export class ApiError extends Error {
    constructor(error: { code: string; message: string; expected?: string; fix?: string; place?: string });
    /** Stable identifier of the kind of error, `<area>.<reason>`: `commands.unknown`. */
    readonly code: string;
    /** Where it happened: `plugin themes, command themes.toggle`. */
    readonly place: string;
    /** What was expected instead. */
    readonly expected: string;
    /** How to fix it. */
    readonly fix: string;
  }

  // values

  /** The type of a setting or of a command argument. */
  export type ValueKind = "boolean" | "integer" | "number" | "text" | "texts";

  /** The value of a setting or of a command argument. */
  export type Value =
    | { tag: "boolean"; val: boolean }
    | { tag: "integer"; val: number }
    | { tag: "number"; val: number }
    | { tag: "text"; val: string }
    | { tag: "texts"; val: readonly string[] };

  // text

  /** A line and UTF-16 code units from the start of the line, both from zero. */
  export interface Position {
    line: number;
    character: number;
  }

  /** From `start` up to and not including `end`. */
  export interface Range {
    start: Position;
    end: Position;
  }

  /** A replacement of a range; an empty range is an insertion, an empty text a deletion. */
  export interface TextEdit {
    range: Range;
    newText: string;
  }

  /** A part of a text of one line: UTF-16 code units from its start. */
  export interface Span {
    start: number;
    end: number;
  }

  // icons (part)

  export type Severity = "error" | "warning" | "information" | "hint";

  export type Icon =
    | { tag: "file"; val: string }
    | { tag: "directory" }
    | { tag: "severity"; val: Severity }
    | { tag: "action"; val: "find" | "search" | "refresh" | "run" | "stop" | "problems" };

  // commands

  export interface Argument {
    name: string;
    value: Value;
  }

  export namespace commands {
    /**
     * Starts a command of any plugin or of the core and returns without waiting for it to end. Throws
     * when it was not started: the command is unknown or the arguments do not fit.
     *
     * @throws {ApiError}
     */
    function execute(command: string, args: readonly Argument[]): void;
  }

  export interface CommandHandler {
    /** Runs a command of this plugin; the core has checked the arguments. The limit is 5 s. */
    run(command: string, args: readonly Argument[]): Promise<void>;
  }

  // settings

  export namespace settings {
    /**
     * The current value of a setting of any plugin or of the core.
     *
     * @throws {ApiError}
     */
    function get(key: string): Value;
  }

  export interface SettingsHandler {
    /** Event: the value of a setting of this plugin changed. The limit is 50 ms. */
    changed(key: string, value: Value): Promise<void>;
  }

  // tool-windows (part)

  export interface ListItem {
    /** Unique in the window and stable. */
    id: string;
    label: string;
    matches: readonly Span[];
    detail?: string;
    icon?: Icon;
  }

  /** What the user did in the window. The payload is the id of a list item or a tree node. */
  export type ToolWindowEvent =
    | { tag: "expanded"; val: string }
    | { tag: "selected"; val: string }
    | { tag: "activated"; val: string };

  export namespace toolWindows {
    /**
     * Says that the content changed, so the core asks for it again. Returns without waiting.
     *
     * @throws {ApiError}
     */
    function refresh(window: string, parent: string | undefined): void;
    /** @throws {ApiError} */
    function show(window: string, focus: boolean): void;
    /** @throws {ApiError} */
    function toggle(window: string): void;
    /** @throws {ApiError} */
    function select(window: string, node: string): void;
  }

  /** The core calls the function of the content kind of the window; leave the others out. */
  export interface ToolWindowHandler {
    /** The items of a list in the order they are shown. The limit is 5 s. */
    listItems?(window: string): Promise<ListItem[]>;
    /** The text of the window. The limit is 5 s. */
    text?(window: string): Promise<string>;
    /** Event: the user did something in the window. The limit is 50 ms. */
    event?(window: string, event: ToolWindowEvent): Promise<void>;
  }

  // documents (part)

  export interface Indentation {
    size: number;
    tabs: boolean;
  }

  /** An open file. */
  export interface Document {
    path: string;
    language: string;
    version: number;
    indentation: Indentation;
  }

  export interface DocumentText {
    version: number;
    text: string;
  }

  export interface DocumentChange {
    path: string;
    previousVersion: number;
    version: number;
    /** Absent when there are too many: take the text with `documents.text`. */
    edits?: readonly TextEdit[];
  }

  /** Something that happened to an open document. */
  export type DocumentEvent =
    | { tag: "opened"; val: Document }
    | { tag: "changed"; val: DocumentChange }
    | { tag: "indentation-changed"; val: Document }
    | { tag: "saved"; val: Document }
    | { tag: "closed"; val: string }
    | { tag: "lost" };

  /** The edits of one file, all in the text before them. */
  export interface DocumentEdits {
    path: string;
    /** Of the open document the ranges belong to; absent for the text on the disk. */
    version?: number;
    edits: readonly TextEdit[];
  }

  export interface ActiveEditor {
    path: string;
    version: number;
    selection: Range;
    caret: Position;
  }

  export namespace documents {
    function openDocuments(): Document[];
    function active(): ActiveEditor | undefined;
    function text(path: string): DocumentText | undefined;
    /** @throws {ApiError} */
    function read(path: string): Promise<string>;
    /**
     * Changes several files at once: all of them or none. One step of undo.
     *
     * @throws {ApiError} `documents.stale` when a version is not the current one.
     */
    function apply(edits: readonly DocumentEdits[]): Promise<void>;
  }

  export interface DocumentHandler {
    /** Event: something happened to a document in one of the languages of the listener. 50 ms. */
    event(event: DocumentEvent): Promise<void>;
  }

  // diagnostics

  export type DiagnosticTag = "unnecessary" | "deprecated";

  export interface Location {
    path: string;
    range: Range;
  }

  export interface RelatedPlace {
    location: Location;
    message: string;
  }

  export interface Diagnostic {
    range: Range;
    severity: Severity;
    message: string;
    code?: string;
    source?: string;
    tags: readonly DiagnosticTag[];
    related: readonly RelatedPlace[];
  }

  export namespace diagnostics {
    /**
     * Replaces everything the provider published about the file; an empty list takes it back.
     *
     * @throws {ApiError}
     */
    function publish(provider: string, path: string, version: number | undefined, diagnostics: readonly Diagnostic[]): void;
  }

  // languages (part): quick fixes. Built-in plugins only in 0.3; PL-8 opens them to third-party ones.

  export type CodeActionKind = "quick-fix" | "refactoring" | "organize-imports" | "source";

  export interface CodeAction {
    title: string;
    kind: CodeActionKind;
    preferred: boolean;
    /** Of the provider, given back to `resolveCodeAction`. */
    data: string;
  }

  export interface LanguageHandler {
    /** What can be done about the range; `kind` limits it to one kind. The limit is 30 s. */
    codeActions?(provider: string, document: Document, range: Range, kind: CodeActionKind | undefined): Promise<CodeAction[]>;
    /** The edits of an action of the last answer to `codeActions`. The core applies them. */
    resolveCodeAction?(provider: string, document: Document, data: string): Promise<DocumentEdits[]>;
  }

  // the plugin

  /** What the entry file exports by default: the handlers its contributions need. */
  export interface Plugin {
    commandHandler?: CommandHandler;
    settingsHandler?: SettingsHandler;
    toolWindowHandler?: ToolWindowHandler;
    documentHandler?: DocumentHandler;
    languageHandler?: LanguageHandler;
  }
}
