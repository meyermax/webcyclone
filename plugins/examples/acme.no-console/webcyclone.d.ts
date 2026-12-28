// The declarations of the contract of plugins of WebCyclone, generated from its description: do not edit, a new
// version of WebCyclone writes a new one.
//
// The module of the services that a plugin on TypeScript imports, and the handlers it exports by default:
//
//     import { documents, type Plugin } from "webcyclone:plugin";
//     export default { commandHandler: { async run(command, args) { … } } } satisfies Plugin;
//
// Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in
// lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`;
// `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

/** Lines in the log of the plugin. A value that is not a string is written as JSON. */
declare var console: {
  debug(...values: unknown[]): void;
  log(...values: unknown[]): void;
  info(...values: unknown[]): void;
  warn(...values: unknown[]): void;
  error(...values: unknown[]): void;
};

/** A text as bytes in UTF-8, such as for `processes.write`. */
declare class TextEncoder {
  readonly encoding: "utf-8";
  encode(text?: string): Uint8Array;
}

/**
 * Bytes in UTF-8 as a text, such as of `processes.read`. A letter may be cut between two parts: with `stream: true` its
 * beginning waits for the next part; the last call goes without it. Bytes that are no text become U+FFFD, with `fatal` a
 * `TypeError`. No other encoding is here (`RangeError`).
 */
declare class TextDecoder {
  constructor(label?: "utf-8" | "utf8", options?: { fatal?: boolean; ignoreBOM?: boolean });
  readonly encoding: "utf-8";
  readonly fatal: boolean;
  readonly ignoreBOM: boolean;
  decode(input?: Uint8Array | ArrayBuffer, options?: { stream?: boolean }): string;
}

declare module "webcyclone:plugin" {
  /** Version of the API these declarations describe. */
  export const apiVersion: "0.4.3";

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

  // text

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

  /**
   * A replacement of a range; an empty range is an insertion, an empty text a deletion. Where the core
   * makes an edit, the line breaks of the new text, whatever they are, become the ones of the file.
   */
  export interface TextEdit {
    range: Range;
    newText: string;
  }

  /**
   * A part of a text of one line, such as a label: UTF-16 code units from the start of it, up to and
   * not including `end`.
   */
  export interface Span {
    start: number;
    end: number;
  }

  // errors

  /** A place in a file of a plugin. */
  export interface SourcePlace {
    /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */
    path: string;
    /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */
    position: Position;
  }

  // values

  /** The value of a setting or of a command argument. */
  export type Value =
    | { tag: "boolean"; val: boolean }
    | { tag: "integer"; val: number }
    | { tag: "number"; val: number }
    | { tag: "text"; val: string }
    | { tag: "texts"; val: string[] };

  // texts

  export interface MessageArgument {
    name: string;
    value: string;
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

  // documents

  export interface Indentation {
    /** Columns. */
    size: number;
    tabs: boolean;
  }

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

  export interface DocumentText {
    version: number;
    text: string;
  }

  /**
   * The change of a text from one version to another. Changes are joined while the plugin handles an
   * earlier event, so the versions may be more than one apart.
   *
   * A plugin with a copy of the text compares the versions. `version` not newer than its copy: it has
   * the change already, because `text` gave it. `previous-version` other than the one of its copy: it
   * missed something and takes the text anew.
   */
  export interface DocumentChange {
    path: string;
    previousVersion: number;
    version: number;
    /**
     * One after another: each range is in the text that the edits before it left. Absent when there
     * are too many of them: take the text with `text`.
     */
    edits?: TextEdit[];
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

  /** Where the user is. */
  export interface ActiveEditor {
    path: string;
    version: number;
    /** Empty when nothing is selected. */
    selection: Range;
    /** The end of the selection that moves. */
    caret: Position;
  }

  /**
   * Something that happened to an open document, see `document-handler.event`.
   *
   * When its file gets another name on the disk, the document is closed and opened with that name; when
   * the file is deleted, the document stays open, with changes that are not saved.
   */
  export type DocumentEvent =
    /** It is open now. `text` gives its text. */
    | { tag: "opened"; val: Document }
    | { tag: "changed"; val: DocumentChange }
    /** It is indented in another way now. The text is the same. */
    | { tag: "indentation-changed"; val: Document }
    /** Its text is on the disk now. */
    | { tag: "saved"; val: Document }
    /** The payload is the path. */
    | { tag: "closed"; val: string }
    /**
     * Some events did not reach the plugin: too many were waiting, a handler did not end in time, or the plugin
     * was being loaded — an event waits for a third-party plugin that it wakes no longer than 40 ms. What is open
     * is in `open-documents`, the texts are in `text`.
     */
    | { tag: "lost" }
    /**
     * The caret or the selection of the editor that has the focus moved, or another editor got the focus:
     * for a listener with `selections`. While the plugin handles an earlier event, these are joined: the last
     * one stays. Added in 0.4.
     */
    | { tag: "selection-changed"; val: ActiveEditor };

  /**
   * The files that are open in the editor and the texts of files.
   *
   * A path here and everywhere else in the API names a file: relative to the root of the project, with
   * `/` between the names and without `.` and `..`, or, for a file outside of the project, absolute, as
   * the system writes it. A plugin may pass the absolute path of a file of the project too, also through
   * a symbolic link to the root; the core always gives the relative one.
   *
   * The language of a document is one of `typescript`, `typescriptreact`, `javascript`,
   * `javascriptreact`, `json`, `jsonc`, `css`, `scss`, `html`, `markdown` and `plaintext`, which is
   * everything else, or the id of a language that a plugin contributes (`languages.language`).
   *
   * A third-party plugin reads the documents and the texts of the files it may read, and changes the
   * ones it may change (`permissions.files`), by their real paths. The list of open documents and the events
   * of a listener are only about the files it may read.
   */
  export const documents: {
    /** The documents that are open in the editor, each once whatever the number of its tabs. From memory. */
    openDocuments(): Document[];
    /** The editor that has the focus, or had it last. */
    active(): ActiveEditor | undefined;
    /**
     * The language of a file by its name, open or not: the built-in languages first, then the ones of the
     * plugins (`languages.language`); `plaintext` for anything else. From memory. Added in 0.4: a plugin does
     * not keep a copy of the table.
     */
    languageOf(path: string): string;
    /**
     * The current text of an open document, with changes that are not saved; absent if it is not open.
     * It is never older than the last event that the plugin got about the document. Its line breaks may
     * be other ones than the file has; positions are the same. A byte order mark is not a part of a text.
     */
    text(path: string): DocumentText | undefined;
    /**
     * The text of any file: the current one of an open document, otherwise the one on the disk. Files
     * that are not text (`documents.not-text`) or too big (`documents.too-big`) are refused. Edits of an
     * open document are made for what `text` gives: it has the version too.
     *
     * @throws {ApiError}
     */
    read(path: string): Promise<string>;
    /**
     * Changes several files at once, each of them listed once: all of them or, after an error, none. An
     * open document is changed like by typing and stays unsaved; a file that is not open is changed on the
     * disk. Returns when it is done: `text` and `read` give the new texts. It goes on when the call is
     * dropped.
     *
     * The change is one step of undo. Taking it back in one file takes it back in the other ones whose text
     * is still the one that the change left; the rest stays as it is, and the user is told.
     *
     * While the user composes a character with an input method, the editor cannot be changed
     * (`documents.busy`).
     *
     * @throws {ApiError}
     */
    apply(edits: readonly DocumentEdits[]): Promise<void>;
    /**
     * Saves the open documents of these files that have changes that are not saved, as Save does: formatted
     * first when the user wants it. Returns when they are written, so that a program that reads the files
     * next, such as git for a commit, reads what the user sees. A file that is not open or has nothing to save
     * is nothing to do. A document that is not written — the file changed on the disk meanwhile, the system
     * refused the write — is `documents.not-saved` with its path; the others are written anyway. It goes on
     * when the call is dropped. Added in 0.3.0.
     *
     * @throws {ApiError}
     */
    save(paths: readonly string[]): Promise<void>;
  };

  // languages

  export interface Location {
    path: string;
    range: Range;
  }

  export type CodeActionKind = "quick-fix" | "refactoring" | "organize-imports" | "source";

  export interface CodeAction {
    /** In the language of the provider. */
    title: string;
    kind: CodeActionKind;
    /** The one that is suggested for the problem. */
    preferred: boolean;
    /** Of the provider, for `resolve-code-action`. */
    data: string;
  }

  /** What a name stands for. It decides the icon. */
  export type SymbolKind = "file" | "directory" | "module" | "class" | "interface" | "type-alias" | "enum" | "enum-member" | "function" | "method" | "constructor" | "property" | "variable" | "constant" | "type-parameter" | "keyword" | "text";

  // diagnostics

  export interface RelatedPlace {
    location: Location;
    /** In the language of the provider. */
    message: string;
  }

  export type Severity = "error" | "warning" | "information" | "hint";

  export type DiagnosticTag = "unnecessary" | "deprecated";

  export interface Diagnostic {
    range: Range;
    severity: Severity;
    /** In the language of the provider. */
    message: string;
    /** `2304` */
    code?: string;
    /** Who found it, for showing: `ts`. */
    source?: string;
    tags: DiagnosticTag[];
    /** Other places that explain it. */
    related: RelatedPlace[];
  }

  /** What is wrong with the code. The editor and the window Problems show it. */
  export const diagnostics: {
    /**
     * Replaces everything that the provider published about the file; an empty list takes it back.
     * `provider` is the id of a language provider; when it is removed, so is what it published. `version`
     * is the one of the open document the ranges belong to; an older one than published before is
     * ignored. Of more than 10 000 diagnostics of a file the first ones are kept.
     *
     * @throws {ApiError}
     */
    publish(provider: string, path: string, version: number | undefined, diagnostics: readonly Diagnostic[]): void;
  };

  // icons

  /** What a tool window or a button is for. */
  export type ActionIcon = "project" | "structure" | "problems" | "find" | "search" | "settings" | "refresh" | "expand-all" | "collapse-all" | "previous" | "next" | "close" | "run" | "stop" | "branch" | "tag" | "stash" | "package" | "script" | "terminal" | "commit" | "history" | "plugin" | "sleeping" | "disabled" | "locked" | "draft" | "frozen" | "add" | "locate";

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

  // commands

  export interface Argument {
    name: string;
    value: Value;
  }

  /**
   * Extension point "commands": actions with a stable id that Find Action, shortcuts and other
   * plugins run.
   */
  export const commands: {
    /**
     * Starts a command of any plugin or of the core and returns without waiting for it to end. A command of
     * a plugin with a `document-listener` is run when the plugin has handled the events that came before
     * it, and the next event comes after the handler has reached its first `await`. The
     * error says why the command was not started: it is unknown or the arguments do not fit. What
     * the handler returns goes to the accounting of the plugin that owns the command; an error is
     * shown to the user too.
     *
     * The core registers its own commands the same way. The one a plugin may rely on in 0.4:
     *
     * - `editor.open-file`, parameter `path: text` (see `documents`): opens a file in an editor tab, and the
     *   focus with it. The optional parameters `line`, `character`, `end-line` and `end-character`, all
     *   `integer`, are a range (see `text`): it is selected, with the caret at its start. `line` is required
     *   for the other ones, `end-line` for `end-character`; `character` and `end-character` are 0 when
     *   absent; without `end-line` nothing is selected.
     *
     * A third-party plugin runs its own commands and `editor.open-file` without a permission; a command
     * of another plugin or another one of the core needs the permission `commands` with its id
     * (`permissions.not-granted`): a plugin does not do with the hands of another one what it may not do
     * itself, such as `git.push`. What only a person does — the questions of the trust and of the
     * permissions, the actions of the window Plugins — no permission allows (`permissions.not-granted`); the
     * answer of a confirmation runs only from its question (`commands.confirmation-only`). `editor.open-file`
     * moves what the person types into the file: a third-party plugin runs it only while a person waits for it,
     * 5 s after they started a command of the plugin or did something in its window (`dialogs.not-asked`).
     * Of a third-party plugin at most 1000 commands are started and have not ended, at most 64 of them in
     * flight — their code has begun and waits at an `await` —, and a chain of commands that start each other is
     * at most 8 deep (`call.too-many`): work for many events is collected and done by one command.
     *
     * @throws {ApiError}
     */
    execute(command: string, args: readonly Argument[]): void;
  };

  // settings

  /** Extension point "settings": the schema of what a plugin lets its user configure. */
  export const settings: {
    /**
     * The current value of a setting of any plugin or of the core.
     *
     * A third-party plugin reads its own settings and the ones of the core that say how the program looks and works; a
     * setting of another plugin is refused, and so is one of the core that says something of the person: their
     * directories, the words they taught the spelling (`permissions.foreign-setting`).
     *
     * @throws {ApiError}
     */
    get(key: string): Value;
  };

  // tool-windows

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

  /** An icon in a cell and what it means: the tooltip of the icon and what a screen reader says. */
  export interface CellIcon {
    icon: Icon;
    label: Label;
  }

  export type TableCell =
    | { tag: "label"; val: Label }
    /** Written by the core in the language of the interface. */
    | { tag: "number"; val: number }
    | { tag: "check"; val: boolean }
    /** See `cell-kind.icon`. */
    | { tag: "icon"; val: CellIcon };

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

  /** Some rows of a table: the ones from `first` on, at most the number that was asked for. */
  export interface TablePage {
    /** How many rows the table has, in all. */
    total: number;
    /** The index of the first of `rows`, from zero. */
    first: number;
    rows: TableRow[];
  }

  export interface TextField {
    value: string;
    /** Key of the text in the empty field. */
    placeholderKey?: string;
  }

  export interface NumberField {
    value?: number;
    min?: number;
    max?: number;
    /** Only whole numbers. */
    integer: boolean;
  }

  export interface FieldChoice {
    value: string;
    label: Label;
  }

  export interface ChoiceField {
    /** The value of a choice; absent: none is chosen yet. */
    value?: string;
    choices: FieldChoice[];
  }

  /** A field and its value. */
  export type FieldKind =
    | { tag: "text"; val: TextField }
    | { tag: "number"; val: NumberField }
    /** A check box, checked or not. */
    | { tag: "check"; val: boolean }
    | { tag: "choice"; val: ChoiceField };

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

  /** A check box that the user checked or cleared. */
  export interface CheckChange {
    /** The id of the tree node, the list item or the row. */
    element: string;
    /** The id of the column of a table; absent for a tree or a list. */
    cell?: string;
    checked: boolean;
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

  /**
   * Extension point "tool windows": panels around the editor. The plugin describes the content with
   * data, the core draws it: a tree, a list, a text, a table or a form. A built-in plugin may draw a
   * window itself (`native`).
   *
   * The core asks for the content when it has to show it, and for a tree one level at a time, so a
   * project with 100 thousand files costs as much as the part of it that is expanded. When the
   * content changes, the plugin calls `refresh` and the core asks again.
   */
  export const toolWindows: {
    /**
     * Says that the content changed, so the core has to ask for it again. `parent` limits the change
     * to the children of one tree node; absent means the whole window: the rows of a table in sight, the
     * fields of a form. Returns without waiting. The core joins repeated calls and asks for nothing while
     * the window is hidden. Only a tree has parents, and a `native` window has no content to ask for
     * (`tool-windows.wrong-content`).
     *
     * @throws {ApiError}
     */
    refresh(window: string, parent: string | undefined): void;
    /**
     * Shows the window and, with `focus`, moves the focus to it. Returns without waiting. A third-party plugin
     * moves the focus only while a person waits for it, 5 s after they started a command of the plugin or did
     * something in its window; otherwise the window is shown and the focus stays where it is.
     *
     * @throws {ApiError}
     */
    show(window: string, focus: boolean): void;
    /**
     * Shows the window and moves the focus to it; hides it if it already has the focus. Returns without
     * waiting. The focus of a window of a third-party plugin as with `show`.
     *
     * @throws {ApiError}
     */
    toggle(window: string): void;
    /**
     * Selects a tree node or a list item by its id and scrolls it into sight, the nodes above it
     * expanded, as when the user moves the selection there; the focus stays where it is and the plugin
     * is not told `selected`: it chose the node itself. A node that the core has not got yet, such as a
     * child it is still asking for, is selected when it comes, unless the user selects another one
     * first. The last call wins. Returns without waiting. Only a tree, a list or a table has nodes: a row of a
     * table is selected by its id (`tool-windows.wrong-content`).
     *
     * @throws {ApiError}
     */
    select(window: string, node: string): void;
  };

  // project

  export type EntryKind = "file" | "directory" | "other";

  export interface DirectoryEntry {
    name: string;
    /** For a symbolic link it is the kind of what the link points to. */
    kind: EntryKind;
    symbolicLink: boolean;
  }

  /** When an entry of a directory was changed. */
  export interface EntryTime {
    name: string;
    /** Milliseconds since the beginning of 1970, UTC. For a symbolic link it is the time of what the link points to. */
    modified: number;
  }

  export type EndedProgram =
    /** The number that `processes.start` gave. */
    | { tag: "process"; val: number }
    /** The number that `terminals.run` gave. */
    | { tag: "run"; val: number };

  /** A program that is gone. */
  export interface ProgramEnd {
    program: EndedProgram;
    /** The exit code; absent when it was killed. */
    code?: number;
  }

  export type ChangeKind = "created" | "changed" | "deleted";

  export interface FileChange {
    path: string;
    kind: ChangeKind;
  }

  /** Something that happened to the project, see `project-handler.event`. */
  export type ProjectEvent =
    /** Whether the project is trusted now. */
    | { tag: "trust-changed"; val: boolean }
    /**
     * Files and directories changed on the disk, whoever changed them. What is inside `.git` is left
     * out. The plugin may have seen some of it already.
     */
    | { tag: "files-changed"; val: FileChange[] }
    /**
     * Too much changed to list it, or some events did not reach the plugin, also while a third-party plugin
     * that is woken was being loaded: look again at these files and directories, at the directories with
     * everything in them. Empty means the whole project, and `is-trusted` too.
     */
    | { tag: "rescan"; val: string[] }
    /**
     * A program that this third-party plugin started is gone, for whatever reason: it ended, it was killed, a person took
     * back its permission or the trust of the project. Only the plugin that started it hears it, whatever
     * `project-listener.file-changes` says, so nobody has to wait in `processes.read` or `terminals.wait` for longer than
     * a command may. What a process wrote last may still be there to read. Of a program that ends at once it may come
     * before the call that started it has given the number. Added in 0.4.3.
     */
    | { tag: "program-ended"; val: ProgramEnd };

  /** The open project. */
  export const project: {
    /**
     * The absolute path of the root without symbolic links, as the system writes it: the one to tell other
     * programs. The core recognizes a file of the project by this path and by the one that the project
     * was opened with.
     */
    root(): Promise<string>;
    /**
     * The entries of a directory of the project, without its subdirectories' content, in no particular
     * order. The root is the empty path. Entries whose names are not Unicode are left out.
     *
     * A third-party plugin needs the permission to read the directory (`permissions.files`), by its
     * real path. Since 0.4.3 it reads a directory outside of the project too, by its absolute path (`absolute-path`), when
     * a person allowed it that place; built-in plugins read the project only.
     *
     * @throws {ApiError}
     */
    readDirectory(path: string): Promise<DirectoryEntry[]>;
    /**
     * When the entries of a directory were changed, in no particular order: a question of its own, since the disk is asked
     * about each entry. An entry whose time the disk does not tell is left out. The path and the permission are the ones of
     * `read-directory`. Added in 0.4.2.
     *
     * @throws {ApiError}
     */
    readTimes(path: string): Promise<EntryTime[]>;
    /**
     * The absolute path of a file or a directory, as the system writes it: for `documents.read`, `read-directory` and the
     * command `editor.open-file`, and for a program, whose arguments nobody expands. `~/` at the beginning is the home
     * directory of the person, as in `permissions.files` of `plugin.toml`, and here only: every other function takes `~`
     * for a name in the project. The other paths are the ones of `documents`. The disk is not looked at: the file may not
     * be there, and symbolic links stay as they are.
     *
     * A third-party plugin needs the permission to read or to write the file (`permissions.files`), by the path as it is
     * written: a path in the home directory has the name of the person. Added in 0.4.3.
     *
     * @throws {ApiError}
     */
    absolutePath(path: string): string;
    /**
     * Whether the user said that the project is trusted. A plugin runs nothing that the project
     * brings, such as its programs and its scripts, while it is not; a third-party plugin runs no program at
     * all then. A person trusts the project with the command `app.trust-project`, which no plugin runs.
     */
    isTrusted(): boolean;
  };

  // search

  /** For the kind `text`; the other ones match the way they think best. */
  export interface SearchOptions {
    /** Only inside of this directory, see `documents`. Absent means the whole project. */
    directory?: string;
    matchCase: boolean;
    wholeWord: boolean;
    regularExpression: boolean;
    /**
     * Masks of file names, such as `*.ts`; one that starts with `!` leaves files out. Empty means
     * every file.
     */
    files: string[];
  }

  export interface SearchQuery {
    /** For `search.add`. */
    run: number;
    /** What the user typed. Not empty; only for the kind `text` it may be nothing but spaces. */
    text: string;
    /**
     * How many results are needed. Of more than that the ones that were added first are kept: a source
     * whose results differ in rank adds the best ones first.
     */
    limit: number;
    options: SearchOptions;
  }

  export interface CommandTarget {
    /** The id of the command. */
    command: string;
    arguments: Argument[];
  }

  /** What choosing a result does. */
  export type SearchTarget =
    /** Opens the file. The payload is the path. */
    | { tag: "file"; val: string }
    /** Opens the file at a place. The preview shows it too. */
    | { tag: "location"; val: Location }
    /** Runs the command. */
    | { tag: "command"; val: CommandTarget };

  export interface SearchResult {
    /**
     * The name of the file or of the symbol, the title of the action, the line of the text. Of more than
     * 500 UTF-16 code units a part is shown, with the first match in it.
     */
    label: string;
    /** The parts of the label that match, in order. */
    matches: Span[];
    /** Shown after the label: the directory, the symbol it is in. */
    detail?: string;
    icon?: Icon;
    /**
     * Of the results of a source the ones with a bigger rank come first, whenever they were added;
     * then the ones that were added earlier.
     */
    rank: number;
    target: SearchTarget;
  }

  /**
   * Extension point "search sources": where the results of Search Everywhere and of Find in Files come
   * from.
   */
  export const search: {
    /**
     * Adds results to a search that runs, at most 1000 at once. The answer says whether more are needed:
     * not when there are enough of them and not when the search is cancelled. Results that are not needed
     * are dropped. Returns at once.
     *
     * @throws {ApiError}
     */
    add(run: number, results: readonly SearchResult[]): boolean;
  };

  // status-bar

  export type StatusLevel = "normal" | "busy" | "warning" | "error";

  export interface Status {
    /** A word or two: of more than 60 characters of a third-party plugin a part is shown. The tooltip says the rest. */
    text: Message;
    /** Shown when the pointer is over the item. */
    tooltip?: Message;
    level: StatusLevel;
    /**
     * Run when the user presses the item. A command that shows a list of choices above the item calls
     * `pick-lists.show` with the anchor `status-item`.
     */
    command?: string;
    /** Shown before the text. */
    icon?: Icon;
  }

  /**
   * How far the call of the plugin whose code runs has come (added in 0.4.1): the indicator of operations at the
   * right of the status bar and its list show it. The plugin gives data, the core draws.
   */
  export interface ProgressReport {
    /**
     * What the call does, one line: "Fetching origin", "Indexing". Absent: what the core calls the call — the title
     * of a command, the words of a search, else the name of the plugin.
     */
    title?: Label;
    /** What exactly now: a file, a phase, "120 of 300 files". Data of more than 500 UTF-16 code units is cut. */
    detail?: Label;
    /**
     * How much is done, from 0 to 1: a value below or above is the nearest end, not a number is absent. Absent:
     * unknown — the bar only shows that the work goes on.
     */
    fraction?: number;
    /**
     * A person may stop the work with the button of the list of operations: the core drops the future of the
     * background task at its next `await`, as when its contribution is removed. Only a background task, and not while
     * it is marked with `background.finish-before-leaving`: the core never cuts what changes the files. A command
     * has no button; a search has one whatever this says.
     */
    stoppable: boolean;
  }

  /** Extension point "status items": texts in the status bar. */
  export const statusBar: {
    /**
     * Changes what the item shows; absent hides it. Returns at once.
     *
     * @throws {ApiError}
     */
    update(item: string, status: Status | undefined): void;
    /**
     * Says how far the call whose code runs now has come — a command, a search of a source, a background task —, or,
     * with `none`, that what it said is over. The core shows it in the status bar once the call has gone on for 500 ms,
     * and takes it away when the call ends: a command and a search are shown for as long as they run, a background
     * task while it reports, until `none`. A report replaces the one before it; at most ten changes a second reach the
     * screen. Outside such a call — in an event, at the top level of the module, after the call has ended — it does
     * nothing: a plugin cannot keep the indicator while its call is over. No permission is needed: a plugin speaks of
     * its own call only. A message of the report must be in the strings of the plugin (`strings.missing-text`).
     *
     * @throws {ApiError}
     */
    progress(report: ProgressReport | undefined): void;
  };

  // notifications

  /** Extension point "notifications": messages that the user can act on. */
  export const notifications: {
    /**
     * Shows the notification until the user closes it or `hide` is called. One that only informs — the
     * severity `information` and no buttons — hides by itself 10 s after it was shown, counted while the
     * pointer is not over it; every notification stays in the history of the window. If it is shown already,
     * with these arguments from now on. The arguments replace `%{name}` in the text. Returns at once.
     *
     * Of a third-party plugin the last 3 are on the screen, the last 20 in the history, and of a text of more than 2000
     * characters a part is shown.
     *
     * @throws {ApiError}
     */
    show(notification: string, arguments: readonly MessageArgument[]): void;
    /**
     * Hides the notification if it is shown. Returns at once.
     *
     * @throws {ApiError}
     */
    hide(notification: string): void;
  };

  // processes

  export interface EnvironmentVariable {
    name: string;
    /** Absent removes the variable, such as a `GIT_DIR` that the application was started with. */
    value?: string;
  }

  /** The size of a pseudoterminal in cells. */
  export interface TerminalSize {
    columns: number;
    rows: number;
  }

  export interface ProcessCommand {
    /**
     * The path of the program, see `documents`, or a name without separators, which is looked for in
     * the directories of `PATH`.
     */
    program: string;
    arguments: string[];
    /** Absent means `project.root`. */
    directory?: string;
    /** Changes of the environment of the application, in this order. */
    environment: EnvironmentVariable[];
    /**
     * What the program gets as the first word of its command line instead of its path, such as `-zsh` for
     * a login shell.
     */
    argv0?: string;
    /**
     * Present: the process gets a pseudoterminal of this size for its input and both of its outputs, and
     * is the leader of a session of its own with the pseudoterminal as the controlling terminal: a shell,
     * a program that draws on the screen. `read` gives `standard` only, the outputs mixed as on a screen;
     * `write` is typing. `kill` and the end of the contribution send the group of the session `SIGHUP`,
     * and 500 ms later `SIGKILL`.
     */
    terminal?: TerminalSize;
  }

  /** Who has the pseudoterminal of a process now. */
  export interface ForegroundGroup {
    /** The name of the program that leads the process group in the foreground: `zsh`, `npm`, `vim`. */
    program: string;
    /** Its current directory, absolute, as the system writes it; absent when the system does not say. */
    directory?: string;
    /** The group is the one of the process itself: a shell waits for a command. */
    leader: boolean;
  }

  export type ProcessOutput =
    /** Bytes of the standard output, at most 64 KiB. */
    | { tag: "standard"; val: Uint8Array }
    /** Bytes of the error output, at most 64 KiB. */
    | { tag: "error"; val: Uint8Array }
    /**
     * The last one: everything the process wrote was read. The payload is the exit code; there is none
     * when the process was killed.
     */
    | { tag: "exited"; val: number | undefined };

  /**
   * Extension point "processes": other programs, such as a linter or a script that a task runs. Open to
   * third-party plugins since 0.4, with two rules: the program of `start` is one that the permission
   * `processes` names, compared as `process-command.program` writes it (`permissions.not-granted`), and the
   * process gets a clean environment: of the application's variables only `PATH`, `HOME`, `USER`, `LOGNAME`,
   * `SHELL`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE` and `TERM`, with `PATH` the one of the shell of the user (see
   * `start`), then the changes of the command. The contribution owns the process, the call names the program.
   *
   * What a process reads and writes is bytes, `Uint8Array` in TypeScript: `new TextEncoder().encode(text)` gives the bytes
   * of a text in UTF-8, and one `TextDecoder` for an output gives the text of its parts, `decode(part, { stream: true })`
   * — a letter may be cut between two of them.
   *
   * A process belongs to a contribution. When that is removed and when the application quits, the core
   * closes the input of the process and 50 ms later ends it; a process with a pseudoterminal is ended without the
   * end of its input, which would end a shell that does not pass its hang-up on to its jobs.
   *
   * A process leads a process group of its own, and the core ends the whole group: what the program started
   * does not outlive it, such as the `ssh` of a `git` that is killed. A program that leaves its group on
   * purpose, such as a daemon, does. The end of a process without a pseudoterminal is `SIGTERM` to its group,
   * so that the program cleans up after itself (`git` removes its `index.lock`), and `SIGKILL` 300 ms later
   * (30 ms when the application quits; 5 s for a process to finish before leaving, also when the application
   * quits, so that it cleans up on a busy machine) or when it has ended. Nobody waits for that time. The end of
   * a process with a pseudoterminal is `SIGHUP` to its program and to the group in the foreground, and 2 s later
   * (30 ms when the application quits), if the program has not left, `SIGKILL` to them and `SIGHUP` to the other
   * groups of its session, whose jobs the program could not end.
   */
  export const processes: {
    /**
     * Starts a program and returns the number of the process. `process` is the id of the contribution.
     *
     * While the project is not trusted, a program inside of it is not started (`processes.untrusted`).
     * That another program does not run the code of the project is up to the plugin. A call that is
     * dropped leaves no process behind.
     *
     * A third-party plugin runs no program at all in a project that is not trusted (`processes.untrusted`);
     * gives no value to a variable that the core gives the program itself — `HOME`, `PATH`, `SHELL`, `USER`,
     * `LOGNAME`, `TMPDIR`, `LANG`, `LC_*`, `TERM`, `XDG_*` and the like — and sets or removes none of the ones
     * that change what a program runs, such as `NODE_OPTIONS`, `DYLD_*`, `GIT_*`
     * (`processes.forbidden-environment`); its other names are its own. Its directory is in the project by its
     * real path (`processes.outside-project`). Its program by its name is looked for in the directories of the
     * `PATH` of the shell of the user, which the program gets: the login shell of the user, interactive, with the
     * environment of the application, prints it once a process, when a program of a third-party plugin starts for the
     * first time. It runs at most 16 programs at once (`processes.too-many`). A shell that does not answer within 5 s, or answers with something that is not a `PATH`, leaves the
     * `PATH` of the application, and `processes.cannot-start` of a program that is not there says why.
     *
     * @throws {ApiError}
     */
    start(process: string, command: ProcessCommand): Promise<number>;
    /**
     * Puts bytes into the queue of the input of the process and returns at once. When more than 16 MiB
     * are waiting there, nothing is added (`processes.queue-full`): the process does not read.
     *
     * @throws {ApiError}
     */
    write(process: number, data: Uint8Array): void;
    /**
     * Closes the input of the process when what is in the queue is written. For a pseudoterminal: when
     * the program reads, it gets the end of its input.
     *
     * @throws {ApiError}
     */
    closeInput(process: number): void;
    /**
     * The next part of what the process writes, in order for each of the two outputs. Waits until there
     * is one. While the plugin does not read, the core keeps a little of it and the process waits; a call
     * that is dropped loses nothing. After `exited` there is nothing to read (`processes.ended`).
     *
     * @throws {ApiError}
     */
    read(process: number): Promise<ProcessOutput>;
    /**
     * Ends the process and its group: `SIGTERM`, then `SIGKILL` (see above). Returns at once; `read` gives
     * `exited` when it is gone.
     * The rest of the output need not be read: the core forgets the process when it is gone. Does nothing
     * to a process that has ended.
     *
     * @throws {ApiError}
     */
    kill(process: number): void;
    /**
     * The process changes the files of the user and is not to be cut in the middle, such as a `git checkout`:
     * before its project closes and before the application quits by its command, the core waits for its end,
     * 30 s at most, and says `doing` meanwhile; the user may stop waiting. Then it is ended as any other. A
     * process with a pseudoterminal, and one that has ended, is not waited for; the call does nothing to it.
     *
     * @throws {ApiError}
     */
    finishBeforeLeaving(process: number, doing: Message): void;
    /**
     * Changes the size of the pseudoterminal of the process; the program is told (`SIGWINCH`). Only a
     * process with a `terminal` has one (`processes.not-a-terminal`). Returns at once.
     *
     * @throws {ApiError}
     */
    resize(process: number, size: TerminalSize): void;
    /**
     * What runs in the foreground of the pseudoterminal of the process; absent when nothing does, such as
     * after its end. Answers at once from the system. Only a process with a `terminal` has one
     * (`processes.not-a-terminal`).
     *
     * @throws {ApiError}
     */
    foreground(process: number): ForegroundGroup | undefined;
  };

  // pick-lists

  export interface PickItem {
    /**
     * What the item says: an action is a text of the string resources, a branch is data. Of more than 500
     * UTF-16 code units of data a part is shown.
     */
    label: Label;
    /** Shown after the label, such as the upstream of a branch; data, shown as it is. */
    detail?: string;
    icon?: Icon;
    /**
     * Key of the title of the group of the item in the string resources, such as "Local" and "Remote".
     * The items of a group are together, the groups in the order of their first items.
     */
    groupKey?: string;
    /** Shown above the others whatever the user types, such as "New Branch…". */
    pinned: boolean;
    /**
     * Run when the user chooses the item; the list is closed then. The command may show another list,
     * such as the actions of a branch.
     */
    command: CommandTarget;
  }

  /** Where the list is shown. */
  export type PickAnchor =
    /** In the middle of the window at the top, as Search Everywhere. */
    | { tag: "center" }
    /** Above a status item of the plugin, the payload is its id; in the middle while it is not shown. */
    | { tag: "status-item"; val: string };

  /**
   * Extension point "pick lists": a short list of choices with a field to filter it, such as the branches
   * of the repository. The plugin gives the items when the list is shown; the core draws the list, filters
   * it by what the user types and runs the command of the chosen item.
   *
   * Open to third-party plugins since 0.4: the core writes the name of the plugin that shows a list over it, so
   * that a plugin does not pass for the application.
   */
  export const pickLists: {
    /**
     * Shows the list and returns at once; the core asks `pick-list-handler.items` for its items with
     * `context`, such as the branch whose actions the list offers. Whatever was shown before closes. When
     * the user closes the list, nothing is run. A third-party plugin shows one only while a person waits for it,
     * as `dialogs.ask-text` (`dialogs.not-asked`), and only over its own status item or in the middle.
     *
     * @throws {ApiError}
     */
    show(list: string, context: string | undefined, anchor: PickAnchor): void;
  };

  // dialogs

  /**
   * Extension points "text prompts" and "confirmations": a field where the user types one line, such as the
   * name of a new branch, and a question whether to do something that cannot be undone, such as deleting a
   * stash. The answer goes to a command: the user takes longer than any call may wait.
   *
   * Open to third-party plugins since 0.4: the core writes the name of the plugin that asks in the dialog, so
   * that a plugin does not pass for the application.
   */
  export const dialogs: {
    /**
     * Shows the field with `initial` in it, selected, and returns at once. `error` is shown under it: why the
     * answer before was not taken, such as a name of a branch that is taken. The command of the prompt gets
     * `arguments` together with `text`, such as the branch the new one starts from. Whatever was shown before
     * closes. A third-party plugin asks only while a person waits for it: 5 s after they started a command of
     * the plugin — its keys, a menu, Find Action, a button, the button of its notification, its search result —
     * or did something in its window (`dialogs.not-asked`). What the core asks the plugin for a person, such as
     * quick fixes, is not such a command. Otherwise it shows a notification with a button. `initial` is a line of at most
     * 10 000 bytes (`call.too-big`).
     *
     * @throws {ApiError}
     */
    askText(prompt: string, initial: string, error: Message | undefined, arguments: readonly Argument[]): void;
    /**
     * Shows the question and returns at once. Whatever was shown before closes. Added in 0.4. A third-party
     * plugin asks only while a person waits for it, as `ask-text` (`dialogs.not-asked`).
     *
     * @throws {ApiError}
     */
    confirm(confirmation: string, texts: readonly MessageArgument[], arguments: readonly Argument[]): void;
  };

  // terminals

  /**
   * Extension point "terminal providers": a program in a tab of the terminal, such as a script of
   * `package.json` that the user watches and answers. One plugin gives the terminal, others run programs in
   * it through the core: a plugin never calls another one, and a build without the terminal works,
   * with an error for the ones that ask (`terminals.no-provider`).
   *
   * The provider is a built-in plugin, one in a registry (`contribution.only-one`). `run`, `wait` and `stop` are
   * open to third-party plugins since 0.4: the program is one that the permission `processes` names, and its
   * environment is clean, as in `processes`.
   */
  export const terminals: {
    /**
     * Runs a program in a new tab of the terminal and returns the number of the run, when the provider has
     * taken it. `title` is the title of the tab, data shown as it is, such as the name of a script. The
     * program runs in the pseudoterminal of the tab, not typed into a shell; a program by its name the provider
     * may start through the shell of the user, so that it finds what the files of the shell put into `PATH`. Its
     * `terminal` is the size of the tab, whatever `command` says. The tab stays after the end, with the code.
     *
     * While the project is not trusted, nothing is run (`terminals.untrusted`): a plugin runs nothing
     * the project brings. What the user types into a shell is not a call. Without a provider:
     * `terminals.no-provider`. The environment and the directory of a run of a third-party plugin follow the
     * rules of `processes.start`, and so does its program: the core finds a name in the `PATH` of the shell of the
     * user (`processes.cannot-start` when it is not there) and gives the provider the program by its absolute path
     * with that `PATH`; the provider starts it as it is, never through the shell, whose files would run with the
     * variables of the plugin. A third-party plugin runs at most 8 programs at once in the terminal and starts at most 20
     * within a minute (`processes.too-many`): each has a tab that stays.
     *
     * @throws {ApiError}
     */
    run(title: string, command: ProcessCommand): Promise<number>;
    /**
     * Completes when the program of the run has ended: its exit code, none when it was killed. Answers at
     * once for a run that has ended. A call that is dropped changes nothing.
     *
     * @throws {ApiError}
     */
    wait(run: number): Promise<number | undefined>;
    /**
     * Ends the program of the run, as `processes.kill` does; the tab stays. Returns at once.
     *
     * @throws {ApiError}
     */
    stop(run: number): void;
  };

  // system

  /**
   * The operating system, and what the sandbox of a third-party plugin has of it.
   *
   * The code of a third-party plugin runs in a sandbox of JavaScript without a browser and without Node: no
   * `fetch`, no `Intl`, no `require` or `process`; bytes are `Uint8Array`, and `TextEncoder` and `TextDecoder` are for UTF-8
   * only.
   * `Date` gives the real time in UTC whatever zone the person is in: `getTimezoneOffset()` is `0` and
   * `getHours()` is the hour in UTC. The offset of the person is not given: ask for it in a setting of the
   * plugin, or show UTC and say so.
   */
  export const system: {
    /**
     * Opens a link with the application the system has for it: the browser, the mail program. Only the
     * schemes `http`, `https` and `mailto`, without spaces and control characters (`system.unsupported-url`);
     * a file is opened by the editor (`editor.open-file`). Ends when the system has taken the link
     * (`system.cannot-open`).
     *
     * A third-party plugin needs the permission `network` with the host of the link, since what is in
     * the link goes out with it; `mailto` is not for third-party plugins. The browser comes over what the person does, so
     * a third-party plugin opens a link only while a person waits for it, as `dialogs.ask-text` (`dialogs.not-asked`).
     *
     * @throws {ApiError}
     */
    openUrl(url: string): Promise<void>;
  };

  // storage

  /** Which store of the plugin. */
  export type Store = "global" | "project";

  /**
   * The data of a plugin: values by keys that the plugin keeps between the runs of the application,
   * such as the mode of a view or the last query. The core keeps them outside of the folder of the plugin and
   * of the project: one store of a plugin everywhere and one in each project. A plugin reaches only its own
   * stores, built-in plugins too; no permission is needed.
   */
  export const storage: {
    /**
     * The value of a key; absent when there is none. From memory.
     *
     * @throws {ApiError}
     */
    get(store: Store, key: string): string | undefined;
    /**
     * The keys that start with `prefix`, in the order of their bytes; an empty prefix gives all. From memory.
     *
     * @throws {ApiError}
     */
    keys(store: Store, prefix: string): string[];
    /**
     * Changes the value of a key in memory at once; absent removes the key. The core writes the store to the
     * disk later, whole, together with other changes, and when the plugin is removed or the application quits.
     * A key is 1 to 256 bytes without control characters (`storage.invalid-key`); a value is at most 1 MiB, a
     * store at most 8 MiB (`storage.too-big`). A value is text: what is not, such as JSON, the plugin writes
     * as text.
     *
     * @throws {ApiError}
     */
    set(store: Store, key: string, value: string | undefined): void;
    /**
     * Ends when what was set before the call is on the disk.
     *
     * @throws {ApiError}
     */
    flush(store: Store): Promise<void>;
  };

  // clipboard

  /**
   * Text on the clipboard of the system. A third-party plugin needs the permission `clipboard` with `read` or
   * `write`.
   */
  export const clipboard: {
    /**
     * The text on the clipboard; absent when there is none, such as when it holds a picture.
     *
     * @throws {ApiError}
     */
    readText(): Promise<string | undefined>;
    /**
     * Puts a text on the clipboard in place of what is there; at most 4 MiB (`clipboard.too-big`).
     *
     * @throws {ApiError}
     */
    writeText(text: string): Promise<void>;
  };

  // secrets

  /**
   * The plugin's own secrets, such as a token of a service, in the keychain of the system: never in a file of
   * the plugin, of the settings or of the project, never in a recording of calls. A plugin reaches only
   * its own; a third-party plugin needs the permission `secrets`. The system may ask the user, so the
   * calls may take seconds.
   */
  export const secrets: {
    /**
     * The value of a secret; absent when there is none. A name is 1 to 128 bytes without control characters
     * (`secrets.invalid-name`).
     *
     * @throws {ApiError}
     */
    get(name: string): Promise<string | undefined>;
    /**
     * Keeps a secret in place of the one with the same name; a value is at most 16 KiB (`secrets.too-big`).
     *
     * @throws {ApiError}
     */
    set(name: string, value: string): Promise<void>;
    /**
     * Removes a secret; one that is not there is nothing to do.
     *
     * @throws {ApiError}
     */
    delete(name: string): Promise<void>;
  };

  // leaving

  /**
   * Something of the plugin would be lost if its project closed or the application quit now, such as a
   * program that runs in the foreground of a terminal. The core asks the user before it closes the project or
   * quits by its command, with every mark in one question, and calls no plugin then. A process that
   * changes files and must not be cut waits instead: `processes.finish-before-leaving`.
   */
  export const leaving: {
    /**
     * A message while there is something to lose: what the question says of the plugin, such as "npm run
     * dev runs in the terminal"; absent when it is over. A plugin has one mark: a call replaces the one before.
     * The mark ends with the plugin. Returns at once.
     *
     * @throws {ApiError}
     */
    mark(doing: Message | undefined): void;
  };

  // themes

  /** What a color is used for. */
  export type ColorRole = "background" | "foreground" | "muted-foreground" | "border" | "accent" | "accent-foreground" | "focus-border" | "selection" | "caret" | "link" | "panel-background" | "panel-foreground" | "title-bar-background" | "status-bar-background" | "tab-bar-background" | "tab-active-background" | "tab-active-foreground" | "row-hover-background" | "row-selected-background" | "popup-background" | "popup-foreground" | "input-border" | "scrollbar" | "error" | "warning" | "success" | "info" | "muted-background" | "vcs-added" | "vcs-modified" | "vcs-deleted" | "vcs-renamed" | "vcs-untracked" | "vcs-ignored" | "vcs-conflicted" | "graph1" | "graph2" | "graph3" | "graph4" | "graph5" | "graph6" | "graph7" | "graph8" | "terminal-foreground" | "terminal-background" | "terminal-cursor" | "terminal-selection" | "ansi-black" | "ansi-red" | "ansi-green" | "ansi-yellow" | "ansi-blue" | "ansi-magenta" | "ansi-cyan" | "ansi-white" | "ansi-bright-black" | "ansi-bright-red" | "ansi-bright-green" | "ansi-bright-yellow" | "ansi-bright-blue" | "ansi-bright-magenta" | "ansi-bright-cyan" | "ansi-bright-white";

  // decorations

  export interface Underline {
    /** Wavy, as under a diagnostic; otherwise straight. */
    wavy: boolean;
    color: ColorRole;
  }

  export interface GutterIcon {
    icon: Icon;
    /** Shown when the pointer is over the icon. */
    tooltip?: Message;
    /** Run when the user clicks the icon. */
    command?: CommandTarget;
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

  export interface Decoration {
    range: Range;
    kind: DecorationKind;
  }

  /**
   * Extension point "decoration sources": how a plugin marks the text in the editor beyond diagnostics,
   * such as the lines a test covers or a value next to its name. The plugin gives the decorations of a
   * file as data; the core draws them, in the colors of the roles of the current theme, so both themes keep
   * their contrast. Open to third-party plugins.
   */
  export const decorations: {
    /**
     * Replaces everything that the source set for the file; an empty list takes it back. `source` is the id of
     * a decoration source of the plugin; when it is removed, so is what it set. `version` is the one of the
     * open document the ranges belong to; an older one than set before is ignored, and ranges move with the
     * edits made after it. Of more than 10 000 decorations of a file the first ones are kept. Returns at once.
     *
     * @throws {ApiError}
     */
    set(source: string, path: string, version: number | undefined, decorations: readonly Decoration[]): void;
  };

  // handlers

  /** What a plugin with commands implements. */
  export interface CommandHandler {
    /**
     * Runs a command of this plugin. The core has checked the arguments against the parameters.
     * The limit is 5 s.
     *
     * Throw `ApiError` to end with an error.
     */
    run(command: string, args: readonly Argument[]): Promise<void> | void;
  }

  /** What a plugin that reacts to changes of its settings implements. */
  export interface SettingsHandler {
    /**
     * Event: the value of a setting of this plugin changed. The limit is 50 ms. A third-party plugin that is woken and
     * not loaded yet gets the last value of each setting that changed meanwhile once it is loaded; one that sleeps is
     * not told and reads its settings when it wakes.
     *
     * Throw `ApiError` to end with an error.
     */
    changed(key: string, value: Value): Promise<void> | void;
  }

  /**
   * What a plugin with tool windows implements. The core calls the function of the content kind of
   * the window, the key `content` of its `[[tool-window]]` in `plugin.toml`; a plugin answers the other ones with
   * an error. A plugin whose windows are all `native` needs none.
   *
   * - `content = "tree"`: `tree-children`, a level at a time.
   * - `content = "list"`: `list-items`.
   * - `content = "text"`: `text`.
   * - `content = { table = { columns = [{ id = "name", title-key = "columns.name", kind = "text" }, { id = "size",
   *   title-key = "columns.size", kind = "number", sortable = true }] } }`: `table-rows`, whose rows have a cell
   *   for each column in the order of `columns`, of the kind of the column: `{ tag: "label", val: … }` for
   *   `text`, `{ tag: "number", val: … }`, `{ tag: "check", val: … }`, `{ tag: "icon", val: … }`.
   * - `content = "form"`: `form`.
   *
   * Each kind may get `event`: what the person did in the window.
   */
  export interface ToolWindowHandler {
    /**
     * The children of a tree node in the order they are shown; without `parent` the top level.
     * The limit is 5 s.
     *
     * Throw `ApiError` to end with an error.
     */
    treeChildren?(window: string, parent: string | undefined): Promise<TreeNode[]> | TreeNode[];
    /**
     * The items of a list in the order they are shown. The limit is 5 s.
     *
     * Throw `ApiError` to end with an error.
     */
    listItems?(window: string): Promise<ListItem[]> | ListItem[];
    /**
     * The text of the window; 100 000 lines are shown, and 5000 characters of a line. The limit is 5 s.
     *
     * Throw `ApiError` to end with an error.
     */
    text?(window: string): Promise<string> | string;
    /**
     * At most `count` rows of a table from the row `first` on, counted from zero, in the order of `sort`, absent: the plugin's own. The
     * core asks for the pages around the rows in sight, again after `refresh` and when the user sorts, and
     * drops answers for an order that is not the current one. The limit is 5 s. Added in 0.4.
     *
     * Throw `ApiError` to end with an error.
     */
    tableRows?(window: string, sort: TableSort | undefined, first: number, count: number): Promise<TablePage> | TablePage;
    /**
     * The fields of a form, with their values. The core asks when the window is shown and after `refresh`;
     * what the user typed meanwhile stays where the field is the same. The limit is 5 s. Added in 0.4.
     *
     * Throw `ApiError` to end with an error.
     */
    form?(window: string): Promise<FormContent> | FormContent;
    /**
     * Event: the user did something in the window. The limit is 50 ms: start a command for anything
     * longer.
     *
     * Throw `ApiError` to end with an error.
     */
    event?(window: string, event: ToolWindowEvent): Promise<void> | void;
  }

  /** What a plugin with a `document-listener` implements. */
  export interface DocumentHandler {
    /**
     * Event: something happened to a document in one of the languages of the listener. The limit is
     * 50 ms. The documents that are open when the plugin is registered are in
     * `documents.open-documents`.
     *
     * Throw `ApiError` to end with an error.
     */
    event(event: DocumentEvent): Promise<void> | void;
  }

  /** What a plugin with a `project-listener` implements. */
  export interface ProjectHandler {
    /**
     * Event: something happened to the project. The limit is 50 ms.
     *
     * Throw `ApiError` to end with an error.
     */
    event(event: ProjectEvent): Promise<void> | void;
  }

  /**
   * What a plugin with a `language-provider` implements: the functions of the features of its providers;
   * it answers the other ones with an error. `provider` is the id of the contribution.
   *
   * The limit is 5 s for what is asked while the user types (`complete`, `resolve-completion`, `hover`,
   * `signatures`, `document-symbols`) and 30 s for the rest: where the user asked and waits, and the marks
   * of the lines, which are asked after a pause.
   */
  export interface LanguageHandler {
    /**
     * What can be done about the range; `kind` limits it to one kind.
     *
     * Throw `ApiError` to end with an error.
     */
    codeActions?(provider: string, document: Document, range: Range, kind: CodeActionKind | undefined): Promise<CodeAction[]> | CodeAction[];
    /**
     * The edits of an action of the last answer to `code-actions`. The core applies them. Empty if the
     * provider did it all with `documents.apply`.
     *
     * Throw `ApiError` to end with an error.
     */
    resolveCodeAction?(provider: string, document: Document, data: string): Promise<DocumentEdits[]> | DocumentEdits[];
  }

  /** What a plugin with search sources implements. */
  export interface SearchHandler {
    /**
     * Looks for the query and adds the results with `search.add` as it finds them. Ends when there are no
     * more. A search that is not needed any more is cancelled: the future is dropped at its next `await`
     * and `search.add` answers no. The limit is 60 s.
     *
     * Throw `ApiError` to end with an error.
     */
    search(source: string, query: SearchQuery): Promise<void> | void;
  }

  /** What a plugin with a `pick-list` implements. */
  export interface PickListHandler {
    /**
     * The items of a list in the order they are shown; of more than 10 000 the first ones are kept. The limit is 5 s.
     *
     * Throw `ApiError` to end with an error.
     */
    items(list: string, context: string | undefined): Promise<PickItem[]> | PickItem[];
  }

  /** What the entry module exports by default: the handlers its contributions need. */
  export interface Plugin {
    commandHandler?: CommandHandler;
    settingsHandler?: SettingsHandler;
    toolWindowHandler?: ToolWindowHandler;
    documentHandler?: DocumentHandler;
    projectHandler?: ProjectHandler;
    languageHandler?: LanguageHandler;
    searchHandler?: SearchHandler;
    pickListHandler?: PickListHandler;
  }
}
