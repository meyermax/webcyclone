# The services of plugins in Rust

Every service a third-party plugin calls and every type it gives and takes, in Rust, as the crate of a port names them: `webcyclone_plugin_sdk::api::<interface>::<function>`. The texts are the ones of the contract, the first sentence of each; the whole text of a service, with its permissions, is the page of its point in TypeScript, linked from its heading.

<!-- Made from the SDK of this WebCyclone (the contract of plugins 0.4.3); do not edit. -->

## How the names and the values are in Rust

- An interface of the contract is a module: `tool-windows` is `api::tool_windows`; a function and a field are in snake case (`read-directory` is `read_directory`); a type is in upper camel case (`list-item` is `ListItem`), a case of a variant or an enum too (`files-changed` is `FilesChanged`).
- `string` is `String`, `list<T>` is `Vec<T>`, `option<T>` is `Option<T>`, `result<T, api-error>` is `Result<T, ApiError>`; numbers are `u32`, `s64` is `i64`, `f64` is `f64`.
- A function that is `async` in the contract is an `async fn`: `.await` it. One that is not answers at once.
- A function that is `async` takes its strings and lists owned (`String`, `Vec<T>`); one that answers at once borrows them (`&str`, `&[T]`, `Option<&T>`).
- A service that may fail returns `Result<_, ApiError>`: pass its error on with `?`, as the TypeScript lets it throw.

## `api::text`

```rust
#[derive(Clone, Copy)]
pub struct Position {
    pub line: u32,
    /// UTF-16 code units from the start of the line.
    pub character: u32,
}

/// From `start` up to and not including `end`, which is not before `start`.
#[derive(Clone, Copy)]
pub struct Range {
    pub start: Position,
    pub end: Position,
}

/// A replacement of a range; an empty range is an insertion, an empty text a deletion.
#[derive(Clone)]
pub struct TextEdit {
    pub range: Range,
    pub new_text: String,
}

/// A part of a text of one line, such as a label: UTF-16 code units from the start of it, up to and not including `end`.
#[derive(Clone, Copy)]
pub struct Span {
    pub start: u32,
    pub end: u32,
}
```

## `api::errors`

Types of other interfaces, which this module names as well (`api::errors::Position` works): `Position` is `api::text::Position`.

```rust
/// A place in a file of a plugin.
#[derive(Clone)]
pub struct SourcePlace {
    /// Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`.
    pub path: String,
    /// See `text`: from zero, the column in UTF-16 code units. A person reads one more of each.
    pub position: Position,
}

/// An error that a person or an agent can act on.
#[derive(Clone)]
pub struct ApiError {
    /// Stable identifier of the kind of error, `<area>.<reason>`: `commands.unknown`. Every code of WebCyclone,
    /// with what to do about it, is on the page `errors.md` of the documentation for agents (`docs.get`).
    pub code: String,
    /// Where it happened: `plugin themes, command themes.toggle`.
    pub place: String,
    /// What happened.
    pub message: String,
    /// What was expected instead.
    pub expected: String,
    /// How to fix it.
    pub fix: String,
    /// Where in the files of a third-party plugin, so that the IDE opens it and lists it among the problems:
    /// the line of `plugin.toml` with the mistake, the place in TypeScript that does not parse, the frame of
    /// the plugin's code that threw. Absent for anything else, such as every error of a built-in plugin.
    pub source: Option<SourcePlace>,
}
```

## `api::values`

```rust
/// The type of a setting or of a command argument.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum ValueKind {
    Boolean,
    Integer,
    Number,
    Text,
    Texts,
}

/// The value of a setting or of a command argument.
#[derive(Clone)]
pub enum Value {
    Boolean(bool),
    Integer(i64),
    Number(f64),
    Text(String),
    Texts(Vec<String>),
}
```

## `api::texts`

```rust
#[derive(Clone)]
pub struct MessageArgument {
    pub name: String,
    pub value: String,
}

/// A text of the plugin's string resources.
#[derive(Clone)]
pub struct Message {
    pub key: String,
    pub arguments: Vec<MessageArgument>,
}

/// What a node of a tree, an item of a list, a cell of a table or a choice says.
#[derive(Clone)]
pub enum Label {
    /// A text of the string resources of the plugin, such as an action or a note: "No package.json in the
    /// project", "Checkout".
    Message(Message),
    /// Data shown as it is, such as the name of a file or of a branch. Of more than 500 UTF-16 code units a
    /// part is shown.
    Data(String),
}
```

## `api::documents` — [`documents`](points/documents.md)

Types of other interfaces, which this module names as well (`api::documents::ApiError` works): `ApiError` is `api::errors::ApiError`, `Position` is `api::text::Position`, `Range` is `api::text::Range`, `TextEdit` is `api::text::TextEdit`.

```rust
pub fn open_documents() -> Vec<Document>;
```

The documents that are open in the editor, each once whatever the number of its tabs.

```rust
pub fn active() -> Option<ActiveEditor>;
```

The editor that has the focus, or had it last.

```rust
pub fn language_of(path: &str) -> String;
```

The language of a file by its name, open or not: the built-in languages first, then the ones of the plugins (`languages.language`); `plaintext` for anything else.

```rust
pub fn text(path: &str) -> Option<DocumentText>;
```

The current text of an open document, with changes that are not saved; absent if it is not open.

```rust
pub async fn read(path: String) -> Result<String, ApiError>;
```

The text of any file: the current one of an open document, otherwise the one on the disk.

```rust
pub async fn apply(edits: Vec<DocumentEdits>) -> Result<(), ApiError>;
```

Changes several files at once, each of them listed once: all of them or, after an error, none.

```rust
pub async fn save(paths: Vec<String>) -> Result<(), ApiError>;
```

Saves the open documents of these files that have changes that are not saved, as Save does: formatted first when the user wants it.

```rust
#[derive(Clone, Copy)]
pub struct Indentation {
    /// Columns.
    pub size: u32,
    pub tabs: bool,
}

/// An open file.
#[derive(Clone)]
pub struct Document {
    pub path: String,
    pub language: String,
    /// Grows with every change of the text. A path never gets the same version twice while the
    /// application runs, also when the file is closed and opened again.
    pub version: u32,
    /// How the file is indented: what `.editorconfig` and the settings say.
    pub indentation: Indentation,
}

#[derive(Clone)]
pub struct DocumentText {
    pub version: u32,
    pub text: String,
}

/// The change of a text from one version to another.
#[derive(Clone)]
pub struct DocumentChange {
    pub path: String,
    pub previous_version: u32,
    pub version: u32,
    /// One after another: each range is in the text that the edits before it left. Absent when there
    /// are too many of them: take the text with `text`.
    pub edits: Option<Vec<TextEdit>>,
}

/// The edits of one file.
#[derive(Clone)]
pub struct DocumentEdits {
    pub path: String,
    /// The version of the open document the ranges belong to: if it is another one by now or the file is
    /// not open any more, the edits are refused (`documents.stale`). Absent when they belong to the text
    /// on the disk: if the file is open and has changes that are not saved, the edits are refused too.
    pub version: Option<u32>,
    pub edits: Vec<TextEdit>,
}

/// Where the user is.
#[derive(Clone)]
pub struct ActiveEditor {
    pub path: String,
    pub version: u32,
    /// Empty when nothing is selected.
    pub selection: Range,
    /// The end of the selection that moves.
    pub caret: Position,
}

/// Something that happened to an open document, see `document-handler.event`.
#[derive(Clone)]
pub enum DocumentEvent {
    /// It is open now. `text` gives its text.
    Opened(Document),
    Changed(DocumentChange),
    /// It is indented in another way now. The text is the same.
    IndentationChanged(Document),
    /// Its text is on the disk now.
    Saved(Document),
    /// The payload is the path.
    Closed(String),
    /// Some events did not reach the plugin: too many were waiting, a handler did not end in time, or the plugin
    /// was being loaded — an event waits for a third-party plugin that it wakes no longer than 40 ms. What is open
    /// is in `open-documents`, the texts are in `text`.
    Lost,
    /// The caret or the selection of the editor that has the focus moved, or another editor got the focus:
    /// for a listener with `selections`. While the plugin handles an earlier event, these are joined: the last
    /// one stays. Added in 0.4.
    SelectionChanged(ActiveEditor),
}
```

## `api::languages`

Types of other interfaces, which this module names as well (`api::languages::Document` works): `Document` is `api::documents::Document`, `DocumentEdits` is `api::documents::DocumentEdits`, `Position` is `api::text::Position`, `Range` is `api::text::Range`, `Span` is `api::text::Span`, `TextEdit` is `api::text::TextEdit`, `Message` is `api::texts::Message`.

```rust
/// What a provider can be asked, a function of `language-handler` each.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum Feature {
    /// `complete` and `resolve-completion`
    Completion,
    Hover,
    /// `signatures`
    Signatures,
    /// `locate` with `declaration`
    Declaration,
    /// `locate` with `implementation`
    Implementation,
    /// `locate` with `type-definition`
    TypeDefinition,
    /// `locate` with `usages`
    Usages,
    /// `prepare-rename` and `rename`
    Rename,
    /// `code-actions` and `resolve-code-action`
    CodeActions,
    /// `format`
    Formatting,
    /// `document-symbols`
    DocumentSymbols,
    /// `line-marks`. A provider with it has `implementation` too: a click on a mark of what is below asks
    /// `locate` with `implementation`.
    LineMarks,
    /// The uses of a name in its document. Built-in plugins only, in a `language-server` too: the client of the servers
    /// asks every server that knows them.
    DocumentHighlights,
    /// The places that a completion leaves to fill in. Built-in plugins only, as `document-highlights`.
    CompletionStops,
    /// The names of parameters and the types that the editor may show between the words. Built-in plugins only, as
    /// `document-highlights`.
    InlayHints,
    /// Who calls a function and whom it calls. Built-in plugins only, as `document-highlights`.
    CallHierarchy,
    /// What a type inherits from and what inherits from it. Built-in plugins only, as `document-highlights`.
    TypeHierarchy,
    /// What an action of `code-actions` would change, before it is chosen. Built-in plugins only, as
    /// `document-highlights`.
    CodeActionPreviews,
    /// The members of the types of a document, also the inherited ones. Built-in plugins only, as `document-highlights`.
    Members,
    /// The code behind a name whose declaration has none. Built-in plugins only, as `document-highlights`.
    SourceDefinitions,
}

/// What the user asks about.
#[derive(Clone)]
pub struct Place {
    pub document: Document,
    pub position: Position,
}

#[derive(Clone)]
pub struct Location {
    pub path: String,
    pub range: Range,
}

/// The user decides with the key how much of what is there already is replaced.
#[derive(Clone)]
pub struct CompletionEdit {
    pub new_text: String,
    /// What is replaced when the item is inserted: usually up to the caret.
    pub insert: Range,
    /// What is replaced when the item takes the place of what is there: usually up to the end of the word.
    pub replace: Range,
}

/// What is needed only for one item of the list.
#[derive(Clone)]
pub struct CompletionDetails {
    /// Absent means the one of the item.
    pub detail: Option<String>,
    /// Markdown.
    pub documentation: Option<String>,
    /// Made together with the one of the item, such as an import. They do not overlap it.
    pub additional_edits: Vec<TextEdit>,
}

#[derive(Clone)]
pub struct HoverText {
    /// Markdown.
    pub contents: String,
    /// What it is about; absent means the word at the position.
    pub range: Option<Range>,
}

#[derive(Clone)]
pub struct SignatureParameter {
    /// In the label of the signature.
    pub label: Span,
    /// Markdown.
    pub documentation: Option<String>,
}

#[derive(Clone)]
pub struct Signature {
    pub label: String,
    /// Markdown.
    pub documentation: Option<String>,
    pub parameters: Vec<SignatureParameter>,
}

#[derive(Clone)]
pub struct SignatureHelp {
    /// Not empty.
    pub signatures: Vec<Signature>,
    /// The index of the one that is called.
    pub active_signature: u32,
    /// The index of the parameter at the caret, if there is one.
    pub active_parameter: Option<u32>,
}

/// Why the signature is asked for.
#[derive(Clone)]
pub enum SignatureReason {
    /// The user asked.
    Asked,
    /// The user typed this character, one of `signature-triggers`.
    Typed(String),
    /// The caret moved or the text changed while a signature is shown.
    Moved,
}

/// What `locate` looks for.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum Target {
    Declaration,
    Implementation,
    TypeDefinition,
    Usages,
}

#[derive(Clone)]
pub struct RenameTarget {
    /// The name to change.
    pub range: Range,
    /// What the field for the new name shows first.
    pub placeholder: String,
}

/// What `prepare-rename` says.
#[derive(Clone)]
pub enum RenameCheck {
    Possible(RenameTarget),
    Refused(Message),
}

/// What `rename` says.
#[derive(Clone)]
pub enum RenameAnswer {
    /// The edits that give it the new name. The core applies them.
    Edits(Vec<DocumentEdits>),
    /// The name is not possible, and why.
    Refused(Message),
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum CodeActionKind {
    QuickFix,
    Refactoring,
    OrganizeImports,
    /// Anything else about the whole file, such as "fix all".
    Source,
}

#[derive(Clone)]
pub struct CodeAction {
    /// In the language of the provider.
    pub title: String,
    pub kind: CodeActionKind,
    /// The one that is suggested for the problem.
    pub preferred: bool,
    /// Of the provider, for `resolve-code-action`.
    pub data: String,
}

/// What a mark before the number of a line says about the declaration whose name is on the line.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum LineMarkKind {
    /// An interface, an abstract class or a member of them that is implemented below.
    Implemented,
    /// A class with classes below it, or a member of it that they override.
    Overridden,
    /// A member that implements a member of an interface or an abstract member above.
    Implements,
    /// A member that overrides a member of a class above.
    Overrides,
}

#[derive(Clone)]
pub struct LineMark {
    /// The name of the declaration: the mark is on its line, and a click puts the caret at its start.
    pub name: Range,
    pub kind: LineMarkKind,
    /// What the pointer over the mark shows.
    pub tooltip: Message,
    /// For `implements` and `overrides`: the declarations above, the nearest ones, at least one. Empty for
    /// the others.
    pub targets: Vec<Location>,
}

/// What a name stands for.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum SymbolKind {
    File,
    Directory,
    Module,
    Class,
    Interface,
    TypeAlias,
    Enum,
    EnumMember,
    Function,
    Method,
    Constructor,
    Property,
    Variable,
    Constant,
    TypeParameter,
    Keyword,
    /// Everything else.
    Text,
}

#[derive(Clone)]
pub struct CompletionItem {
    pub label: String,
    pub kind: SymbolKind,
    /// Shown after the label: a signature, a type.
    pub detail: Option<String>,
    /// Shown at the end of the row: the module it comes from.
    pub origin: Option<String>,
    /// What is compared with the word before the caret; absent means the label.
    pub filter_text: Option<String>,
    /// The items are ordered by it; absent means the label.
    pub sort_text: Option<String>,
    /// What is inserted; absent means the label in the place of the word at the caret.
    pub edit: Option<CompletionEdit>,
    /// The one the provider recommends.
    pub preselected: bool,
    pub deprecated: bool,
    /// Of the provider, for `resolve-completion`.
    pub data: String,
}

#[derive(Clone)]
pub struct CompletionList {
    pub items: Vec<CompletionItem>,
    /// There are more: ask again when the user types on. Otherwise the core filters this list.
    pub incomplete: bool,
}

/// The symbols are listed before the ones inside them.
#[derive(Clone)]
pub struct DocumentSymbol {
    pub name: String,
    /// Shown after the name: a signature.
    pub detail: Option<String>,
    pub kind: SymbolKind,
    /// How many symbols it is inside of.
    pub depth: u32,
    /// The whole symbol.
    pub range: Range,
    /// Its name: where the caret goes.
    pub selection: Range,
}
```

## `api::diagnostics` — [`diagnostics`](points/diagnostics.md)

Types of other interfaces, which this module names as well (`api::diagnostics::ApiError` works): `ApiError` is `api::errors::ApiError`, `Location` is `api::languages::Location`, `Range` is `api::text::Range`.

```rust
pub fn publish(provider: &str, path: &str, version: Option<u32>, diagnostics: &[Diagnostic]) -> Result<(), ApiError>;
```

Replaces everything that the provider published about the file; an empty list takes it back.

```rust
#[derive(Clone)]
pub struct RelatedPlace {
    pub location: Location,
    /// In the language of the provider.
    pub message: String,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum Severity {
    Error,
    Warning,
    Information,
    /// Not shown among the problems, only in the editor.
    Hint,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum DiagnosticTag {
    /// The code is not used: the editor fades it.
    Unnecessary,
    /// The editor strikes it out.
    Deprecated,
}

#[derive(Clone)]
pub struct Diagnostic {
    pub range: Range,
    pub severity: Severity,
    /// In the language of the provider.
    pub message: String,
    /// `2304`
    pub code: Option<String>,
    /// Who found it, for showing: `ts`.
    pub source: Option<String>,
    pub tags: Vec<DiagnosticTag>,
    /// Other places that explain it.
    pub related: Vec<RelatedPlace>,
}
```

## `api::icons`

Types of other interfaces, which this module names as well (`api::icons::Severity` works): `Severity` is `api::diagnostics::Severity`, `SymbolKind` is `api::languages::SymbolKind`.

```rust
/// What a tool window or a button is for.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum ActionIcon {
    Project,
    Structure,
    Problems,
    /// What was found, such as the usages of a name.
    Find,
    Search,
    Settings,
    Refresh,
    ExpandAll,
    CollapseAll,
    Previous,
    Next,
    Close,
    /// Starts something, such as a script.
    Run,
    /// Ends what runs.
    Stop,
    /// A branch of a version control system.
    Branch,
    Tag,
    /// Changes put aside.
    Stash,
    /// A package, such as one with a `package.json`.
    Package,
    /// A script, such as one of `package.json`.
    Script,
    /// A terminal, where the user types commands and programs run.
    Terminal,
    /// A commit of a version control system, and the window where one is made.
    Commit,
    /// The history of a version control system: its commits, as a log shows them.
    History,
    /// A plugin, and the window of the plugins. Added in 0.4, as the ones below.
    Plugin,
    /// Waits for the first thing that needs it, such as a plugin whose code has not run.
    Sleeping,
    /// Turned off by a person.
    Disabled,
    /// Kept closed until a person trusts it, such as a plugin of a project that is not trusted.
    Locked,
    /// Changes as its sources do, such as a plugin that runs from its sources.
    Draft,
    /// Does not change as its sources do, such as a plugin that runs from its snapshot.
    Frozen,
    /// Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.
    Add,
    /// Shows where something is, such as the file of the editor in a tree.
    Locate,
}

/// What an icon stands for.
#[derive(Clone)]
pub enum Icon {
    /// The type of a file. The payload is its name or its path.
    File(String),
    Directory,
    Symbol(SymbolKind),
    Severity(Severity),
    Action(ActionIcon),
    /// A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host
    /// reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of
    /// shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no
    /// second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.
    /// Added in 0.4.3.
    Picture(String),
}
```

## `api::commands` — [`commands`](points/commands.md)

Types of other interfaces, which this module names as well (`api::commands::ApiError` works): `ApiError` is `api::errors::ApiError`, `Value` is `api::values::Value`.

```rust
pub fn execute(command: &str, args: &[Argument]) -> Result<(), ApiError>;
```

Starts a command of any plugin or of the core and returns without waiting for it to end.

```rust
#[derive(Clone)]
pub struct Argument {
    pub name: String,
    pub value: Value,
}
```

## `api::settings` — [`settings`](points/settings.md)

Types of other interfaces, which this module names as well (`api::settings::ApiError` works): `ApiError` is `api::errors::ApiError`, `Value` is `api::values::Value`.

```rust
pub fn get(key: &str) -> Result<Value, ApiError>;
```

The current value of a setting of any plugin or of the core.

## `api::tool_windows` — [`tool-windows`](points/tool-windows.md)

Types of other interfaces, which this module names as well (`api::tool_windows::ApiError` works): `ApiError` is `api::errors::ApiError`, `Icon` is `api::icons::Icon`, `Span` is `api::text::Span`, `Label` is `api::texts::Label`.

```rust
pub fn refresh(window: &str, parent: Option<&str>) -> Result<(), ApiError>;
```

Says that the content changed, so the core has to ask for it again.

```rust
pub fn show(window: &str, focus: bool) -> Result<(), ApiError>;
```

Shows the window and, with `focus`, moves the focus to it.

```rust
pub fn toggle(window: &str) -> Result<(), ApiError>;
```

Shows the window and moves the focus to it; hides it if it already has the focus.

```rust
pub fn select(window: &str, node: &str) -> Result<(), ApiError>;
```

Selects a tree node or a list item by its id and scrolls it into sight, the nodes above it expanded, as when the user moves the selection there; the focus stays where it is and the plugin is not told `selected`: it chose the node itself.

```rust
/// A side of the main window.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum Dock {
    Left,
    Right,
    Bottom,
}

#[derive(Clone)]
pub struct TreeNode {
    /// Unique in the window and stable: after `refresh` the core finds the expanded and the
    /// selected nodes by their ids.
    pub id: String,
    /// Of more than 500 UTF-16 code units a part is shown, with the first match in it.
    pub label: Label,
    /// The parts of the label that stand out, in order: in the text that is shown.
    pub matches: Vec<Span>,
    /// Shown after the label: a path, a count, a signature.
    pub detail: Option<String>,
    pub icon: Option<Icon>,
    /// The node may have children. The core asks for them when the user expands the node.
    pub expandable: bool,
    /// The node is shown expanded until the user collapses it. In a window of a third-party plugin some 500 nodes open
    /// by themselves; the others the user expands.
    pub expanded: bool,
    /// Something is going on, such as a script that runs: the core shows that it is.
    pub busy: bool,
    /// The file or the directory the node stands for, see `documents`: the core shows its status
    /// (`vcs`). A directory that it does not name, such as a group of results, has none.
    pub path: Option<String>,
    /// A check box before the label, checked or not; absent: none. The user checks it at once, and the plugin
    /// is told (`tool-window-event.checked`). Added in 0.4.
    pub check: Option<bool>,
}

#[derive(Clone)]
pub struct ListItem {
    /// Unique in the window and stable, see `tree-node.id`.
    pub id: String,
    /// See `tree-node.label`.
    pub label: Label,
    pub matches: Vec<Span>,
    pub detail: Option<String>,
    pub icon: Option<Icon>,
    /// See `tree-node.check`.
    pub check: Option<bool>,
}

/// What the cells of a column are.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum CellKind {
    Text,
    /// Aligned to the right.
    Number,
    /// A check box: the user checks it at once, and the plugin is told (`tool-window-event.checked`).
    Check,
    /// An icon, such as the state of something. Added in 0.4.
    Icon,
}

/// An icon in a cell and what it means: the tooltip of the icon and what a screen reader says.
#[derive(Clone)]
pub struct CellIcon {
    pub icon: Icon,
    pub label: Label,
}

#[derive(Clone)]
pub enum TableCell {
    Label(Label),
    /// Written by the core in the language of the interface.
    Number(f64),
    Check(bool),
    /// See `cell-kind.icon`.
    Icon(CellIcon),
}

#[derive(Clone)]
pub struct TableRow {
    /// Unique in the table and stable, see `tree-node.id`: the selection and the events name it.
    pub id: String,
    /// One for each column, in the order of the columns.
    pub cells: Vec<TableCell>,
}

/// The order the user chose.
#[derive(Clone)]
pub struct TableSort {
    /// The id of a sortable column.
    pub by: String,
    pub descending: bool,
}

/// Some rows of a table: the ones from `first` on, at most the number that was asked for.
#[derive(Clone)]
pub struct TablePage {
    /// How many rows the table has, in all.
    pub total: u32,
    /// The index of the first of `rows`, from zero.
    pub first: u32,
    pub rows: Vec<TableRow>,
}

#[derive(Clone)]
pub struct TextField {
    pub value: String,
    /// Key of the text in the empty field.
    pub placeholder_key: Option<String>,
}

#[derive(Clone, Copy)]
pub struct NumberField {
    pub value: Option<f64>,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// Only whole numbers.
    pub integer: bool,
}

#[derive(Clone)]
pub struct FieldChoice {
    pub value: String,
    pub label: Label,
}

#[derive(Clone)]
pub struct ChoiceField {
    /// The value of a choice; absent: none is chosen yet.
    pub value: Option<String>,
    pub choices: Vec<FieldChoice>,
}

/// A field and its value.
#[derive(Clone)]
pub enum FieldKind {
    Text(TextField),
    Number(NumberField),
    /// A check box, checked or not.
    Check(bool),
    Choice(ChoiceField),
}

#[derive(Clone)]
pub struct FormField {
    /// Unique in the form: the name of the argument of the command.
    pub id: String,
    /// Key of the label in the string resources.
    pub label_key: String,
    /// Key of the text under the field.
    pub description_key: Option<String>,
    /// The button is inactive while the field is empty.
    pub required: bool,
    pub kind: FieldKind,
    /// Why the plugin did not take the value, shown under the field in the color of errors: it gives it with
    /// the answer to `form` after the command, which calls `refresh`.
    pub error: Option<Label>,
}

#[derive(Clone)]
pub struct FormSubmit {
    /// Key of the title of the button.
    pub title_key: String,
    /// A command of the plugin with a parameter for each field, named by its id: `text` for a text and a
    /// choice, `number` or `integer` for a number, `boolean` for a check box. The button runs it with the
    /// values, an empty field without its argument. The core checks the arguments as for any command.
    pub command: String,
}

/// Fields that the user fills and a button that runs a command of the plugin with them.
#[derive(Clone)]
pub struct FormContent {
    /// The ids unique in the form (`tool-windows.invalid-form`). At most 100 fields, with at most 1000 choices each.
    pub fields: Vec<FormField>,
    pub submit: FormSubmit,
}

/// A check box that the user checked or cleared.
#[derive(Clone)]
pub struct CheckChange {
    /// The id of the tree node, the list item or the row.
    pub element: String,
    /// The id of the column of a table; absent for a tree or a list.
    pub cell: Option<String>,
    pub checked: bool,
}

/// What the user did in the window.
#[derive(Clone)]
pub enum ToolWindowEvent {
    /// Expanded a tree node. A notification only: the core asks for the children itself.
    Expanded(String),
    /// Moved the selection to an element.
    Selected(String),
    /// Pressed Enter on an element or double-clicked it.
    Activated(String),
    /// Checked or cleared a check box. Added in 0.4.
    Checked(CheckChange),
}
```

## `api::project` — [`project`](points/project.md)

Types of other interfaces, which this module names as well (`api::project::ApiError` works): `ApiError` is `api::errors::ApiError`.

```rust
pub async fn root() -> String;
```

The absolute path of the root without symbolic links, as the system writes it: the one to tell other programs.

```rust
pub async fn read_directory(path: String) -> Result<Vec<DirectoryEntry>, ApiError>;
```

The entries of a directory of the project, without its subdirectories' content, in no particular order.

```rust
pub async fn read_times(path: String) -> Result<Vec<EntryTime>, ApiError>;
```

When the entries of a directory were changed, in no particular order: a question of its own, since the disk is asked about each entry.

```rust
pub fn absolute_path(path: &str) -> Result<String, ApiError>;
```

The absolute path of a file or a directory, as the system writes it: for `documents.read`, `read-directory` and the command `editor.open-file`, and for a program, whose arguments nobody expands.

```rust
pub fn is_trusted() -> bool;
```

Whether the user said that the project is trusted.

```rust
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum EntryKind {
    File,
    Directory,
    /// A socket, a device, a broken symbolic link.
    Other,
}

#[derive(Clone)]
pub struct DirectoryEntry {
    pub name: String,
    /// For a symbolic link it is the kind of what the link points to.
    pub kind: EntryKind,
    pub symbolic_link: bool,
}

/// When an entry of a directory was changed.
#[derive(Clone)]
pub struct EntryTime {
    pub name: String,
    /// Milliseconds since the beginning of 1970, UTC. For a symbolic link it is the time of what the link points to.
    pub modified: u64,
}

#[derive(Clone, Copy)]
pub enum EndedProgram {
    /// The number that `processes.start` gave.
    Process(u32),
    /// The number that `terminals.run` gave.
    Run(u32),
}

/// A program that is gone.
#[derive(Clone, Copy)]
pub struct ProgramEnd {
    pub program: EndedProgram,
    /// The exit code; absent when it was killed.
    pub code: Option<i32>,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum ChangeKind {
    /// For a directory its contents are new too.
    Created,
    Changed,
    /// For a directory its contents are gone too.
    Deleted,
}

#[derive(Clone)]
pub struct FileChange {
    pub path: String,
    pub kind: ChangeKind,
}

/// Something that happened to the project, see `project-handler.event`.
#[derive(Clone)]
pub enum ProjectEvent {
    /// Whether the project is trusted now.
    TrustChanged(bool),
    /// Files and directories changed on the disk, whoever changed them. What is inside `.git` is left
    /// out. The plugin may have seen some of it already.
    FilesChanged(Vec<FileChange>),
    /// Too much changed to list it, or some events did not reach the plugin, also while a third-party plugin
    /// that is woken was being loaded: look again at these files and directories, at the directories with
    /// everything in them. Empty means the whole project, and `is-trusted` too.
    Rescan(Vec<String>),
    /// A program that this third-party plugin started is gone, for whatever reason: it ended, it was killed, a person took
    /// back its permission or the trust of the project. Only the plugin that started it hears it, whatever
    /// `project-listener.file-changes` says, so nobody has to wait in `processes.read` or `terminals.wait` for longer than
    /// a command may. What a process wrote last may still be there to read. Of a program that ends at once it may come
    /// before the call that started it has given the number. Added in 0.4.3.
    ProgramEnded(ProgramEnd),
}
```

## `api::search` — [`search`](points/search.md)

Types of other interfaces, which this module names as well (`api::search::Argument` works): `Argument` is `api::commands::Argument`, `ApiError` is `api::errors::ApiError`, `Icon` is `api::icons::Icon`, `Location` is `api::languages::Location`, `Span` is `api::text::Span`.

```rust
pub fn add(run: u32, results: &[SearchResult]) -> Result<bool, ApiError>;
```

Adds results to a search that runs, at most 1000 at once.

```rust
/// The tabs of Search Everywhere.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum SearchKind {
    Files,
    Symbols,
    Actions,
    Text,
}

/// For the kind `text`; the other ones match the way they think best.
#[derive(Clone)]
pub struct SearchOptions {
    /// Only inside of this directory, see `documents`. Absent means the whole project.
    pub directory: Option<String>,
    pub match_case: bool,
    pub whole_word: bool,
    pub regular_expression: bool,
    /// Masks of file names, such as `*.ts`; one that starts with `!` leaves files out. Empty means
    /// every file.
    pub files: Vec<String>,
}

#[derive(Clone)]
pub struct SearchQuery {
    /// For `search.add`.
    pub run: u32,
    /// What the user typed. Not empty; only for the kind `text` it may be nothing but spaces.
    pub text: String,
    /// How many results are needed. Of more than that the ones that were added first are kept: a source
    /// whose results differ in rank adds the best ones first.
    pub limit: u32,
    pub options: SearchOptions,
}

#[derive(Clone)]
pub struct CommandTarget {
    /// The id of the command.
    pub command: String,
    pub arguments: Vec<Argument>,
}

/// What choosing a result does.
#[derive(Clone)]
pub enum SearchTarget {
    /// Opens the file. The payload is the path.
    File(String),
    /// Opens the file at a place. The preview shows it too.
    Location(Location),
    /// Runs the command.
    Command(CommandTarget),
}

#[derive(Clone)]
pub struct SearchResult {
    /// The name of the file or of the symbol, the title of the action, the line of the text. Of more than
    /// 500 UTF-16 code units a part is shown, with the first match in it.
    pub label: String,
    /// The parts of the label that match, in order.
    pub matches: Vec<Span>,
    /// Shown after the label: the directory, the symbol it is in.
    pub detail: Option<String>,
    pub icon: Option<Icon>,
    /// Of the results of a source the ones with a bigger rank come first, whenever they were added;
    /// then the ones that were added earlier.
    pub rank: i32,
    pub target: SearchTarget,
}
```

## `api::status_bar` — [`status-bar`](points/status-bar.md)

Types of other interfaces, which this module names as well (`api::status_bar::ApiError` works): `ApiError` is `api::errors::ApiError`, `Icon` is `api::icons::Icon`, `Label` is `api::texts::Label`, `Message` is `api::texts::Message`.

```rust
pub fn update(item: &str, status: Option<&Status>) -> Result<(), ApiError>;
```

Changes what the item shows; absent hides it.

```rust
pub fn progress(report: Option<&ProgressReport>) -> Result<(), ApiError>;
```

Says how far the call whose code runs now has come — a command, a search of a source, a background task —, or, with `none`, that what it said is over.

```rust
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum StatusLevel {
    Normal,
    /// Something is going on: the core shows that it is.
    Busy,
    Warning,
    Error,
}

#[derive(Clone)]
pub struct Status {
    /// A word or two: of more than 60 characters of a third-party plugin a part is shown. The tooltip says the rest.
    pub text: Message,
    /// Shown when the pointer is over the item.
    pub tooltip: Option<Message>,
    pub level: StatusLevel,
    /// Run when the user presses the item. A command that shows a list of choices above the item calls
    /// `pick-lists.show` with the anchor `status-item`.
    pub command: Option<String>,
    /// Shown before the text.
    pub icon: Option<Icon>,
}

/// How far the call of the plugin whose code runs has come (added in 0.4.1): the indicator of operations at the right of the status bar and its list show it.
#[derive(Clone)]
pub struct ProgressReport {
    /// What the call does, one line: "Fetching origin", "Indexing". Absent: what the core calls the call — the title
    /// of a command, the words of a search, else the name of the plugin.
    pub title: Option<Label>,
    /// What exactly now: a file, a phase, "120 of 300 files". Data of more than 500 UTF-16 code units is cut.
    pub detail: Option<Label>,
    /// How much is done, from 0 to 1: a value below or above is the nearest end, not a number is absent. Absent:
    /// unknown — the bar only shows that the work goes on.
    pub fraction: Option<f64>,
    /// A person may stop the work with the button of the list of operations: the core drops the future of the
    /// background task at its next `await`, as when its contribution is removed. Only a background task, and not while
    /// it is marked with `background.finish-before-leaving`: the core never cuts what changes the files. A command
    /// has no button; a search has one whatever this says.
    pub stoppable: bool,
}
```

## `api::notifications` — [`notifications`](points/notifications.md)

Types of other interfaces, which this module names as well (`api::notifications::Severity` works): `Severity` is `api::diagnostics::Severity`, `ApiError` is `api::errors::ApiError`, `MessageArgument` is `api::texts::MessageArgument`.

```rust
pub fn show(notification: &str, arguments: &[MessageArgument]) -> Result<(), ApiError>;
```

Shows the notification until the user closes it or `hide` is called.

```rust
pub fn hide(notification: &str) -> Result<(), ApiError>;
```

Hides the notification if it is shown.

## `api::processes` — [`processes`](points/processes.md)

Types of other interfaces, which this module names as well (`api::processes::ApiError` works): `ApiError` is `api::errors::ApiError`, `Message` is `api::texts::Message`.

```rust
pub async fn start(process: String, command: ProcessCommand) -> Result<u32, ApiError>;
```

Starts a program and returns the number of the process.

```rust
pub fn write(process: u32, data: &[u8]) -> Result<(), ApiError>;
```

Puts bytes into the queue of the input of the process and returns at once.

```rust
pub fn close_input(process: u32) -> Result<(), ApiError>;
```

Closes the input of the process when what is in the queue is written.

```rust
pub async fn read(process: u32) -> Result<ProcessOutput, ApiError>;
```

The next part of what the process writes, in order for each of the two outputs.

```rust
pub fn kill(process: u32) -> Result<(), ApiError>;
```

Ends the process and its group: `SIGTERM`, then `SIGKILL` (see above).

```rust
pub fn finish_before_leaving(process: u32, doing: &Message) -> Result<(), ApiError>;
```

The process changes the files of the user and is not to be cut in the middle, such as a `git checkout`: before its project closes and before the application quits by its command, the core waits for its end, 30 s at most, and says `doing` meanwhile; the user may stop waiting.

```rust
pub fn resize(process: u32, size: TerminalSize) -> Result<(), ApiError>;
```

Changes the size of the pseudoterminal of the process; the program is told (`SIGWINCH`).

```rust
pub fn foreground(process: u32) -> Result< Option<ForegroundGroup>, ApiError, >;
```

What runs in the foreground of the pseudoterminal of the process; absent when nothing does, such as after its end.

```rust
#[derive(Clone)]
pub struct EnvironmentVariable {
    pub name: String,
    /// Absent removes the variable, such as a `GIT_DIR` that the application was started with.
    pub value: Option<String>,
}

/// The size of a pseudoterminal in cells.
#[derive(Clone, Copy)]
pub struct TerminalSize {
    pub columns: u16,
    pub rows: u16,
}

#[derive(Clone)]
pub struct ProcessCommand {
    /// The path of the program, see `documents`, or a name without separators, which is looked for in
    /// the directories of `PATH`.
    pub program: String,
    pub arguments: Vec<String>,
    /// Absent means `project.root`.
    pub directory: Option<String>,
    /// Changes of the environment of the application, in this order.
    pub environment: Vec<EnvironmentVariable>,
    /// What the program gets as the first word of its command line instead of its path, such as `-zsh` for
    /// a login shell.
    pub argv0: Option<String>,
    /// Present: the process gets a pseudoterminal of this size for its input and both of its outputs, and
    /// is the leader of a session of its own with the pseudoterminal as the controlling terminal: a shell,
    /// a program that draws on the screen. `read` gives `standard` only, the outputs mixed as on a screen;
    /// `write` is typing. `kill` and the end of the contribution send the group of the session `SIGHUP`,
    /// and 500 ms later `SIGKILL`.
    pub terminal: Option<TerminalSize>,
}

/// Who has the pseudoterminal of a process now.
#[derive(Clone)]
pub struct ForegroundGroup {
    /// The name of the program that leads the process group in the foreground: `zsh`, `npm`, `vim`.
    pub program: String,
    /// Its current directory, absolute, as the system writes it; absent when the system does not say.
    pub directory: Option<String>,
    /// The group is the one of the process itself: a shell waits for a command.
    pub leader: bool,
}

#[derive(Clone)]
pub enum ProcessOutput {
    /// Bytes of the standard output, at most 64 KiB.
    Standard(Vec<u8>),
    /// Bytes of the error output, at most 64 KiB.
    Error(Vec<u8>),
    /// The last one: everything the process wrote was read. The payload is the exit code; there is none
    /// when the process was killed.
    Exited(Option<i32>),
}
```

## `api::pick_lists` — [`pick-lists`](points/pick-lists.md)

Types of other interfaces, which this module names as well (`api::pick_lists::ApiError` works): `ApiError` is `api::errors::ApiError`, `Icon` is `api::icons::Icon`, `CommandTarget` is `api::search::CommandTarget`, `Label` is `api::texts::Label`.

```rust
pub fn show(list: &str, context: Option<&str>, anchor: &PickAnchor) -> Result<(), ApiError>;
```

Shows the list and returns at once; the core asks `pick-list-handler.items` for its items with `context`, such as the branch whose actions the list offers.

```rust
#[derive(Clone)]
pub struct PickItem {
    /// What the item says: an action is a text of the string resources, a branch is data. Of more than 500
    /// UTF-16 code units of data a part is shown.
    pub label: Label,
    /// Shown after the label, such as the upstream of a branch; data, shown as it is.
    pub detail: Option<String>,
    pub icon: Option<Icon>,
    /// Key of the title of the group of the item in the string resources, such as "Local" and "Remote".
    /// The items of a group are together, the groups in the order of their first items.
    pub group_key: Option<String>,
    /// Shown above the others whatever the user types, such as "New Branch…".
    pub pinned: bool,
    /// Run when the user chooses the item; the list is closed then. The command may show another list,
    /// such as the actions of a branch.
    pub command: CommandTarget,
}

/// Where the list is shown.
#[derive(Clone)]
pub enum PickAnchor {
    /// In the middle of the window at the top, as Search Everywhere.
    Center,
    /// Above a status item of the plugin, the payload is its id; in the middle while it is not shown.
    StatusItem(String),
}
```

## `api::dialogs` — [`dialogs`](points/dialogs.md)

Types of other interfaces, which this module names as well (`api::dialogs::Argument` works): `Argument` is `api::commands::Argument`, `ApiError` is `api::errors::ApiError`, `Message` is `api::texts::Message`, `MessageArgument` is `api::texts::MessageArgument`.

```rust
pub fn ask_text(prompt: &str, initial: &str, error: Option<&Message>, arguments: &[Argument]) -> Result<(), ApiError>;
```

Shows the field with `initial` in it, selected, and returns at once.

```rust
pub fn confirm(confirmation: &str, texts: &[MessageArgument], arguments: &[Argument]) -> Result<(), ApiError>;
```

Shows the question and returns at once.

## `api::terminals` — [`terminals`](points/terminals.md)

Types of other interfaces, which this module names as well (`api::terminals::ApiError` works): `ApiError` is `api::errors::ApiError`, `ProcessCommand` is `api::processes::ProcessCommand`.

```rust
pub async fn run(title: String, command: ProcessCommand) -> Result<u32, ApiError>;
```

Runs a program in a new tab of the terminal and returns the number of the run, when the provider has taken it.

```rust
pub async fn wait(run: u32) -> Result<Option<i32>, ApiError>;
```

Completes when the program of the run has ended: its exit code, none when it was killed.

```rust
pub fn stop(run: u32) -> Result<(), ApiError>;
```

Ends the program of the run, as `processes.kill` does; the tab stays.

## `api::system` — [`system`](points/system.md)

Types of other interfaces, which this module names as well (`api::system::ApiError` works): `ApiError` is `api::errors::ApiError`.

```rust
pub async fn open_url(url: String) -> Result<(), ApiError>;
```

Opens a link with the application the system has for it: the browser, the mail program.

## `api::storage` — [`storage`](points/storage.md)

Types of other interfaces, which this module names as well (`api::storage::ApiError` works): `ApiError` is `api::errors::ApiError`.

```rust
pub fn get(store: Store, key: &str) -> Result<Option<String>, ApiError>;
```

The value of a key; absent when there is none.

```rust
pub fn keys(store: Store, prefix: &str) -> Result<Vec<String>, ApiError>;
```

The keys that start with `prefix`, in the order of their bytes; an empty prefix gives all.

```rust
pub fn set(store: Store, key: &str, value: Option<&str>) -> Result<(), ApiError>;
```

Changes the value of a key in memory at once; absent removes the key.

```rust
pub async fn flush(store: Store) -> Result<(), ApiError>;
```

Ends when what was set before the call is on the disk.

```rust
/// Which store of the plugin.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum Store {
    /// The same in every project.
    Global,
    /// The one of the open project.
    Project,
}
```

## `api::clipboard` — [`clipboard`](points/clipboard.md)

Types of other interfaces, which this module names as well (`api::clipboard::ApiError` works): `ApiError` is `api::errors::ApiError`.

```rust
pub async fn read_text() -> Result< Option<String>, ApiError, >;
```

The text on the clipboard; absent when there is none, such as when it holds a picture.

```rust
pub async fn write_text(text: String) -> Result<(), ApiError>;
```

Puts a text on the clipboard in place of what is there; at most 4 MiB (`clipboard.too-big`).

## `api::secrets` — [`secrets`](points/secrets.md)

Types of other interfaces, which this module names as well (`api::secrets::ApiError` works): `ApiError` is `api::errors::ApiError`.

```rust
pub async fn get(name: String) -> Result<Option<String>, ApiError>;
```

The value of a secret; absent when there is none.

```rust
pub async fn set(name: String, value: String) -> Result<(), ApiError>;
```

Keeps a secret in place of the one with the same name; a value is at most 16 KiB (`secrets.too-big`).

```rust
pub async fn delete(name: String) -> Result<(), ApiError>;
```

Removes a secret; one that is not there is nothing to do.

## `api::leaving` — [`leaving`](points/leaving.md)

Types of other interfaces, which this module names as well (`api::leaving::ApiError` works): `ApiError` is `api::errors::ApiError`, `Message` is `api::texts::Message`.

```rust
pub fn mark(doing: Option<&Message>) -> Result<(), ApiError>;
```

A message while there is something to lose: what the question says of the plugin, such as "npm run dev runs in the terminal"; absent when it is over.

## `api::themes`

```rust
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum Appearance {
    Light,
    Dark,
}

/// What a color is used for.
#[derive(Clone, Copy, Eq, Ord, PartialEq, PartialOrd)]
pub enum ColorRole {
    /// The window behind everything else.
    Background,
    Foreground,
    /// Text of secondary importance, such as a description.
    MutedForeground,
    Border,
    /// The color that marks what is active: a default button, the focused tab.
    Accent,
    AccentForeground,
    /// The ring around the focused element.
    FocusBorder,
    /// Selected text.
    Selection,
    Caret,
    Link,
    /// Tool windows.
    PanelBackground,
    PanelForeground,
    TitleBarBackground,
    StatusBarBackground,
    TabBarBackground,
    TabActiveBackground,
    TabActiveForeground,
    /// A row of a tree or a list.
    RowHoverBackground,
    RowSelectedBackground,
    /// Menus, palettes and hints.
    PopupBackground,
    PopupForeground,
    InputBorder,
    Scrollbar,
    Error,
    Warning,
    Success,
    Info,
    /// Behind what stands back, such as the folded lines of a difference.
    MutedBackground,
    /// The name of a file in a tree or on a tab by its state in the version control system (`vcs`).
    /// Without them: `success`, `info`, `muted-foreground`, `info`, `error`, `warning`, `error`.
    VcsAdded,
    VcsModified,
    VcsDeleted,
    VcsRenamed,
    VcsUntracked,
    VcsIgnored,
    VcsConflicted,
    /// The lines of the graph of the log, one for each branch, round, on `panel-background`.
    Graph1,
    Graph2,
    Graph3,
    Graph4,
    Graph5,
    Graph6,
    Graph7,
    Graph8,
    /// The terminal. Its text and what is behind it; without them `foreground` and `background`.
    TerminalForeground,
    TerminalBackground,
    /// Without it `caret`.
    TerminalCursor,
    /// Without it `selection`.
    TerminalSelection,
    /// The 16 colors that programs name by number, 0 to 15.
    AnsiBlack,
    AnsiRed,
    AnsiGreen,
    AnsiYellow,
    AnsiBlue,
    AnsiMagenta,
    AnsiCyan,
    AnsiWhite,
    AnsiBrightBlack,
    AnsiBrightRed,
    AnsiBrightGreen,
    AnsiBrightYellow,
    AnsiBrightBlue,
    AnsiBrightMagenta,
    AnsiBrightCyan,
    AnsiBrightWhite,
}
```

## `api::decorations` — [`decorations`](points/decorations.md)

Types of other interfaces, which this module names as well (`api::decorations::ApiError` works): `ApiError` is `api::errors::ApiError`, `Icon` is `api::icons::Icon`, `CommandTarget` is `api::search::CommandTarget`, `Range` is `api::text::Range`, `Message` is `api::texts::Message`, `ColorRole` is `api::themes::ColorRole`.

```rust
pub fn set(source: &str, path: &str, version: Option<u32>, decorations: &[Decoration]) -> Result<(), ApiError>;
```

Replaces everything that the source set for the file; an empty list takes it back.

```rust
#[derive(Clone, Copy)]
pub struct Underline {
    /// Wavy, as under a diagnostic; otherwise straight.
    pub wavy: bool,
    pub color: ColorRole,
}

#[derive(Clone)]
pub struct GutterIcon {
    pub icon: Icon,
    /// Shown when the pointer is over the icon.
    pub tooltip: Option<Message>,
    /// Run when the user clicks the icon.
    pub command: Option<CommandTarget>,
}

#[derive(Clone)]
pub enum DecorationKind {
    Underline(Underline),
    /// A line through the text.
    Strikethrough,
    /// The text stands back, as code that is not used.
    Faded,
    TextColor(ColorRole),
    /// Behind the text of the range, up to the end of the text of each line.
    Background(ColorRole),
    /// An icon on the margin of the first line of the range.
    GutterIcon(GutterIcon),
    /// A mark on the scroll bar at the lines of the range.
    Ruler(ColorRole),
}

#[derive(Clone)]
pub struct Decoration {
    pub range: Range,
    pub kind: DecorationKind,
}
```

