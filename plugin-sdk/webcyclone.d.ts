// Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/typescript.rs`.
// Do not edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//
// The module of the services that a plugin on TypeScript imports, and the handlers it exports by default:
//
//     import { documents, type Plugin } from "webcyclone:plugin";
//     export default { commandHandler: { async run(command, args) { … } } } satisfies Plugin;
//
// Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields
// in lower camel case, cases of enums and tags of variants as in WIT. A variant is `{ tag, val }`; `s64` is a
// number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.

/** Lines in the log of the plugin. A value that is not a string is written as JSON. */
declare var console: {
  debug(...values: unknown[]): void;
  log(...values: unknown[]): void;
  info(...values: unknown[]): void;
  warn(...values: unknown[]): void;
  error(...values: unknown[]): void;
};

declare module "webcyclone:plugin" {
  /** Version of the API these declarations describe (PL-4). */
  export const apiVersion: "0.3.0";

  /**
   * An error that a person or an agent can act on (AG-6). A service throws it; a handler throws it to end
   * with an error. Anything else a handler throws ends it with the error `plugin.exception` and the place
   * in the source.
   */
  export class ApiError extends Error {
    constructor(error: { code: string; message: string; place?: string; expected?: string; fix?: string });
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

  /** The value of a setting or of a command argument. */
  export type Value =
    | { tag: "boolean"; val: boolean }
    | { tag: "integer"; val: number }
    | { tag: "number"; val: number }
    | { tag: "text"; val: string }
    | { tag: "texts"; val: string[] };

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
     * Some events did not reach the plugin: too many were waiting or a handler did not end in time.
     * What is open is in `open-documents`, the texts are in `text`.
     */
    | { tag: "lost" };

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
   * The files that are open in the editor and the texts of files.
   *
   * A path here and everywhere else in the API names a file: relative to the root of the project, with
   * `/` between the names and without `.` and `..`, or, for a file outside of the project, absolute, as
   * the system writes it. A plugin may pass the absolute path of a file of the project too, also through
   * a symbolic link to the root; the core always gives the relative one.
   *
   * The language of a document is one of `typescript`, `typescriptreact`, `javascript`,
   * `javascriptreact`, `json`, `jsonc`, `css`, `scss`, `html`, `markdown` and `plaintext`, which is
   * everything else.
   *
   * PL-14: the permission to read and to change files is checked here (stage 4).
   */
  export namespace documents {
    function openDocuments(): Document[];
    /** The editor that has the focus, or had it last. */
    function active(): ActiveEditor | undefined;
    /**
     * The current text of an open document, with changes that are not saved; absent if it is not open.
     * It is never older than the last event that the plugin got about the document. Its line breaks may
     * be other ones than the file has; positions are the same. A byte order mark is not a part of a text.
     */
    function text(path: string): DocumentText | undefined;
    /**
     * The text of any file: the current one of an open document, otherwise the one on the disk. Files
     * that are not text (`documents.not-text`) or too big (`documents.too-big`) are refused. Edits of an
     * open document are made for what `text` gives: it has the version too.
     *
     * @throws {ApiError}
     */
    function read(path: string): Promise<string>;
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
    function apply(edits: readonly DocumentEdits[]): Promise<void>;
    /**
     * Saves the open documents of these files that have changes that are not saved, as Save does: formatted
     * first when the user wants it. Returns when they are written, so that a program that reads the files
     * next, such as git for a commit, reads what the user sees. A file that is not open or has nothing to save
     * is nothing to do. A document that is not written — the file changed on the disk meanwhile, the system
     * refused the write — is `documents.not-saved` with its path; the others are written anyway. It goes on
     * when the call is dropped. Added in 0.3.0 by step 6 of stage 3 (the window Commit).
     *
     * @throws {ApiError}
     */
    function save(paths: readonly string[]): Promise<void>;
  }

  // languages

  export interface Location {
    path: string;
    range: Range;
  }

  /** What a name stands for. It decides the icon. */
  export type SymbolKind = "file" | "directory" | "module" | "class" | "interface" | "type-alias" | "enum" | "enum-member" | "function" | "method" | "constructor" | "property" | "variable" | "constant" | "type-parameter" | "keyword" | "text";

  // diagnostics

  export type Severity = "error" | "warning" | "information" | "hint";

  // icons

  /** What a tool window or a button is for. */
  export type ActionIcon = "project" | "structure" | "problems" | "find" | "search" | "settings" | "refresh" | "expand-all" | "collapse-all" | "previous" | "next" | "close" | "run" | "stop" | "branch" | "tag" | "stash" | "package" | "script" | "terminal" | "commit" | "history";

  /** What an icon stands for. Which picture it is, the core decides (UI-5). */
  export type Icon =
    /** The type of a file. The payload is its name or its path. */
    | { tag: "file"; val: string }
    | { tag: "directory" }
    | { tag: "symbol"; val: SymbolKind }
    | { tag: "severity"; val: Severity }
    | { tag: "action"; val: ActionIcon };

  // commands

  export interface Argument {
    name: string;
    value: Value;
  }

  /**
   * Extension point "commands": actions with a stable id that Find Action, shortcuts and other
   * plugins run.
   */
  export namespace commands {
    /**
     * Starts a command of any plugin or of the core and returns without waiting for it to end. A command of
     * a plugin with a `document-listener` is run when the plugin has handled the events that came before
     * it, and the next event comes after the handler has reached its first `await`. The
     * error says why the command was not started: it is unknown or the arguments do not fit. What
     * the handler returns goes to the accounting of the plugin that owns the command; an error is
     * shown to the user too.
     *
     * The core registers its own commands the same way. The ones a plugin may rely on in 0.2:
     *
     * - `editor.open-file`, parameter `path: text` (see `documents`): opens a file in an editor tab. The
     *   optional parameters `line`, `character`, `end-line` and `end-character`, all `integer`, are a
     *   range (see `text`): it is selected, with the caret at its start. `line` is required for the other
     *   ones, `end-line` for `end-character`; `character` and `end-character` are 0 when absent; without
     *   `end-line` nothing is selected;
     * - `ui.select-theme`, parameter `theme: text`: switches to the theme with this id;
     * - `app.trust-project`: asks the user whether the project is trusted (SEC-2).
     *
     * PL-14: a permission check for commands that act on files or processes goes here (stage 4).
     *
     * @throws {ApiError}
     */
    function execute(command: string, args: readonly Argument[]): void;
  }

  // settings

  /** Extension point "settings": the schema of what a plugin lets its user configure. */
  export namespace settings {
    /**
     * The current value of a setting of any plugin or of the core.
     *
     * PL-14: what a third-party plugin may read is checked here (stage 4).
     *
     * @throws {ApiError}
     */
    function get(key: string): Value;
  }

  // tool-windows

  export interface TreeNode {
    /**
     * Unique in the window and stable: after `refresh` the core finds the expanded and the
     * selected nodes by their ids.
     */
    id: string;
    /** Of more than 500 UTF-16 code units a part is shown, with the first match in it. */
    label: string;
    /** The parts of the label that stand out, in order. */
    matches: Span[];
    /** Shown after the label: a path, a count, a signature. */
    detail?: string;
    icon?: Icon;
    /** The node may have children. The core asks for them when the user expands the node. */
    expandable: boolean;
    /** The node is shown expanded until the user collapses it. */
    expanded: boolean;
    /** Something is going on, such as a script that runs: the core shows that it is. */
    busy: boolean;
    /**
     * The file or the directory the node stands for, see `documents`: the core shows its status
     * (`vcs`). A directory that it does not name, such as a group of results, has none.
     */
    path?: string;
  }

  export interface ListItem {
    /** Unique in the window and stable, see `tree-node.id`. */
    id: string;
    /** See `tree-node.label`. */
    label: string;
    matches: Span[];
    detail?: string;
    icon?: Icon;
  }

  /** What the user did in the window. The payload is the id of a tree node or a list item. */
  export type ToolWindowEvent =
    /** Expanded a tree node. A notification only: the core asks for the children itself. */
    | { tag: "expanded"; val: string }
    /** Moved the selection to an element. */
    | { tag: "selected"; val: string }
    /** Pressed Enter on an element or double-clicked it. */
    | { tag: "activated"; val: string };

  /**
   * Extension point "tool windows": panels around the editor. The plugin describes the content with
   * data, the core draws it (AR-5). A built-in plugin may draw a window itself (`native`).
   *
   * The core asks for the content when it has to show it, and for a tree one level at a time, so a
   * project with 100 thousand files costs as much as the part of it that is expanded. When the
   * content changes, the plugin calls `refresh` and the core asks again.
   */
  export namespace toolWindows {
    /**
     * Says that the content changed, so the core has to ask for it again. `parent` limits the change
     * to the children of one tree node; absent means the whole window. Returns without waiting. The
     * core joins repeated calls and asks for nothing while the window is hidden. Only a tree has parents,
     * and a `native` window has no content to ask for (`tool-windows.wrong-content`).
     *
     * @throws {ApiError}
     */
    function refresh(window: string, parent: string | undefined): void;
    /**
     * Shows the window and, with `focus`, moves the focus to it. Returns without waiting.
     *
     * @throws {ApiError}
     */
    function show(window: string, focus: boolean): void;
    /**
     * Shows the window and moves the focus to it; hides it if it already has the focus. Returns without
     * waiting.
     *
     * @throws {ApiError}
     */
    function toggle(window: string): void;
    /**
     * Selects a tree node or a list item by its id and scrolls it into sight, the nodes above it
     * expanded, as when the user moves the selection there; the focus stays where it is and the plugin
     * is not told `selected`: it chose the node itself. A node that the core has not got yet, such as a
     * child it is still asking for, is selected when it comes, unless the user selects another one
     * first. The last call wins. Returns without waiting. Only a tree or a list has nodes
     * (`tool-windows.wrong-content`).
     *
     * @throws {ApiError}
     */
    function select(window: string, node: string): void;
  }

  // project

  export type EntryKind = "file" | "directory" | "other";

  export interface DirectoryEntry {
    name: string;
    /** For a symbolic link it is the kind of what the link points to. */
    kind: EntryKind;
    symbolicLink: boolean;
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
     * Too much changed to list it, or some events did not reach the plugin: look again at these files
     * and directories, at the directories with everything in them. Empty means the whole project, and
     * `is-trusted` too.
     */
    | { tag: "rescan"; val: string[] };

  /** The open project. */
  export namespace project {
    /**
     * The absolute path of the root without symbolic links, as the system writes it: the one to tell other
     * programs. The core recognizes a file of the project by this path and by the one that the project
     * was opened with.
     */
    function root(): Promise<string>;
    /**
     * The entries of a directory of the project, without its subdirectories' content, in no particular
     * order. The root is the empty path. Entries whose names are not Unicode are left out.
     *
     * PL-14: the permission to read files is checked here (stage 4).
     *
     * @throws {ApiError}
     */
    function readDirectory(path: string): Promise<DirectoryEntry[]>;
    /**
     * Whether the user said that the project is trusted (SEC-2). A plugin runs nothing that the project
     * brings, such as its programs and its scripts, while it is not. The command `app.trust-project`
     * asks the user.
     */
    function isTrusted(): boolean;
  }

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
  export namespace search {
    /**
     * Adds results to a search that runs, at most 1000 at once. The answer says whether more are needed:
     * not when there are enough of them and not when the search is cancelled. Results that are not needed
     * are dropped. Returns at once.
     *
     * @throws {ApiError}
     */
    function add(run: number, results: readonly SearchResult[]): boolean;
  }

  // status-bar

  export type StatusLevel = "normal" | "busy" | "warning" | "error";

  export interface Status {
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

  /** Extension point "status items": texts in the status bar (PL-9, UI-7). */
  export namespace statusBar {
    /**
     * Changes what the item shows; absent hides it. Returns at once.
     *
     * @throws {ApiError}
     */
    function update(item: string, status: Status | undefined): void;
  }

  // notifications

  /** Extension point "notifications": messages that the user can act on (PL-9). */
  export namespace notifications {
    /**
     * Shows the notification until the user closes it or `hide` is called; if it is shown already, with
     * these arguments from now on. The arguments replace `%{name}` in the text. Returns at once.
     *
     * @throws {ApiError}
     */
    function show(notification: string, arguments: readonly MessageArgument[]): void;
    /**
     * @throws {ApiError}
     */
    function hide(notification: string): void;
  }

  // system

  /** The operating system. */
  export namespace system {
    /**
     * Opens a link with the application the system has for it: the browser, the mail program. Only the
     * schemes `http`, `https` and `mailto`, without spaces and control characters (`system.unsupported-url`);
     * a file is opened by the editor (`editor.open-file`). Ends when the system has taken the link
     * (`system.cannot-open`).
     *
     * PL-14: the permission to open links is checked here (stage 4).
     *
     * @throws {ApiError}
     */
    function openUrl(url: string): Promise<void>;
  }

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
     * Event: the value of a setting of this plugin changed. The limit is 50 ms.
     *
     * Throw `ApiError` to end with an error.
     */
    changed(key: string, value: Value): Promise<void> | void;
  }

  /**
   * What a plugin with tool windows implements. The core calls the function of the content kind of
   * the window; a plugin answers the other ones with an error. A plugin whose windows are all `native`
   * needs none.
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
     * The text of the window. The limit is 5 s.
     *
     * Throw `ApiError` to end with an error.
     */
    text?(window: string): Promise<string> | string;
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

  /** What the entry module exports by default: the handlers its contributions need. */
  export interface Plugin {
    commandHandler?: CommandHandler;
    settingsHandler?: SettingsHandler;
    toolWindowHandler?: ToolWindowHandler;
    documentHandler?: DocumentHandler;
    projectHandler?: ProjectHandler;
    searchHandler?: SearchHandler;
  }
}
