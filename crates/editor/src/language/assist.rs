//! What the language providers say, in the editor (NAV-2): the completion list, the hover, the signature.
//! One assistant for each document; everything goes through `Calls` of the core and the contract, never
//! to a plugin directly (AR-1, AR-3).
//!
//! A keystroke never waits for a provider (AR-4): a question is a `Request` of the core in a task of the
//! window, and the next keystroke drops it, which cancels it. While the answer is on its way the list that
//! is shown stays, refined by what was typed, so it does not blink. Why this way and not the menu of
//! gpui-kit: `docs/decisions/0025`, part B.

use std::{collections::HashMap, ops::Range as Offsets, rc::Rc};

use gpui_kit::{
    App, AppContext as _, Context, Div, Entity, EntityId, FontWeight, Global, HighlightStyle,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, ParentElement as _, Render,
    SharedString, Stateful, StatefulInteractiveElement as _, Styled as _, StyledText, Subscription,
    Task, TestSupportExt as _, WeakEntity, Window,
    component::{
        ActiveTheme as _,
        input::{
            EditorState, Enter, Escape, HoverProvider, IndentInline, InputEditsEvent, MoveDown,
            MoveUp, Rope,
        },
        text::TextView,
    },
    deferred, div,
    prelude::FluentBuilder as _,
    px,
};
use rust_i18n::t;
use webcyclone_core::{
    Calls,
    api::{
        commands::Command,
        documents::Document as DocumentRecord,
        documents::DocumentEvent,
        languages::{Feature, SignatureHelp, SignatureReason, Target},
        manifest::Contribution,
        menus::{Menu, MenuItem},
        positions,
        settings::{Setting, Settings as _},
        text::Position,
        values::{Value, ValueKind},
    },
};
use webcyclone_ui::{commands, key_contexts};

use super::{
    completion::{self, Shown, is_part_of_a_name},
    popup::{CaretPopup, Side},
    tools,
};
use crate::{
    document::{Document, DocumentUpdate},
    services::Services,
};

/// Shows the completion list at the caret.
pub const COMPLETE: &str = "editor.complete";
/// Shows the signature of the call the caret is in.
pub const PARAMETER_INFO: &str = "editor.parameter-info";
/// Shows what the provider says about the name at the caret.
pub const QUICK_DOCUMENTATION: &str = "editor.quick-documentation";

/// The setting: whether the list comes by itself while a name or a trigger character is typed.
pub const COMPLETE_WHILE_TYPING: &str = "editor.complete-while-typing";

/// The tools of step 7 (NAV-3, NAV-4, NAV-5, ED-6).
pub const GO_TO_DECLARATION: &str = "editor.go-to-declaration";
pub const GO_TO_IMPLEMENTATION: &str = "editor.go-to-implementation";
pub const GO_TO_TYPE_DECLARATION: &str = "editor.go-to-type-declaration";
pub const FIND_USAGES: &str = "editor.find-usages";
pub const SHOW_USAGES: &str = "editor.show-usages";
pub const RENAME: &str = "editor.rename";
pub const SHOW_INTENTIONS: &str = "editor.show-intentions";
pub const OPTIMIZE_IMPORTS: &str = "editor.optimize-imports";
pub const REFORMAT: &str = "editor.reformat";
pub const NEXT_ERROR: &str = "editor.next-error";
pub const PREVIOUS_ERROR: &str = "editor.previous-error";
pub const SHOW_ERROR_DESCRIPTION: &str = "editor.show-error-description";
/// The setting: whether Save and Save All format the document first (ED-6).
pub const FORMAT_ON_SAVE: &str = "editor.format-on-save";

/// The commands of the assistant with the keys of their titles.
const COMMANDS: [(&str, &str); 15] = [
    (COMPLETE, "commands.complete"),
    (PARAMETER_INFO, "commands.parameter_info"),
    (QUICK_DOCUMENTATION, "commands.quick_documentation"),
    (GO_TO_DECLARATION, "commands.go_to_declaration"),
    (GO_TO_IMPLEMENTATION, "commands.go_to_implementation"),
    (GO_TO_TYPE_DECLARATION, "commands.go_to_type_declaration"),
    (FIND_USAGES, "commands.find_usages"),
    (SHOW_USAGES, "commands.show_usages"),
    (RENAME, "commands.rename"),
    (SHOW_INTENTIONS, "commands.show_intentions"),
    (OPTIMIZE_IMPORTS, "commands.optimize_imports"),
    (REFORMAT, "commands.reformat"),
    (NEXT_ERROR, "commands.next_error"),
    (PREVIOUS_ERROR, "commands.previous_error"),
    (SHOW_ERROR_DESCRIPTION, "commands.show_error_description"),
];

/// The items of the menu of the editor, among the groups of its actions (`crate::actions`: the clipboard 10,
/// the selection 30, the code 40, the folding 50, the search 60) as the reference has them: the context
/// actions on top, the usages and the renaming after the clipboard, the formatting with the code, the
/// places last. The core's groups are tens.
const MENU: [(&str, i32, i32); 8] = [
    (SHOW_INTENTIONS, 0, 10),
    (FIND_USAGES, 20, 10),
    (RENAME, 20, 20),
    (REFORMAT, 40, 100),
    (OPTIMIZE_IMPORTS, 40, 110),
    (GO_TO_DECLARATION, 70, 10),
    (GO_TO_IMPLEMENTATION, 70, 20),
    (GO_TO_TYPE_DECLARATION, 70, 30),
];

/// Element ids of the views, for the tests and the readers of the screen.
pub const COMPLETION_LIST_ID: &str = "completion-list";
pub const COMPLETION_DOCUMENTATION_ID: &str = "completion-documentation";
pub const SIGNATURE_ID: &str = "signature-help";

/// The commands of the assistant, in the manifest of the editor.
pub(crate) fn contributions() -> Vec<Contribution> {
    let command = |id: &str, title_key: &str| {
        Command {
            id: id.into(),
            title_key: title_key.into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        }
        .into()
    };
    let mut contributions: Vec<Contribution> = COMMANDS
        .iter()
        .map(|(id, title_key)| command(id, title_key))
        .collect();
    let setting = |key: &str, default: bool, description_key: &str| {
        Setting {
            key: key.into(),
            kind: ValueKind::Boolean,
            default: Value::Boolean(default),
            description_key: description_key.into(),
            choices: Vec::new(),
            program: false,
        }
        .into()
    };
    contributions.push(setting(
        COMPLETE_WHILE_TYPING,
        true,
        "settings.complete_while_typing",
    ));
    contributions.push(setting(FORMAT_ON_SAVE, false, "settings.format_on_save"));
    let menu = MENU.iter().map(|(command, group, order)| {
        MenuItem {
            command: (*command).into(),
            menu: Menu::Editor,
            group: *group,
            order: *order,
        }
        .into()
    });
    contributions.extend(menu);
    contributions
}

pub(crate) fn is_command(id: &str) -> bool {
    COMMANDS.iter().any(|(command, _)| *command == id) || super::windows::is_command(id)
}

/// The commands are the core's own: they run in the keystroke (`docs/decisions/0022`) and only send a
/// question.
pub(crate) fn add_commands(
    services: Rc<Services>,
    tabs: WeakEntity<crate::tabs::EditorTabs>,
    cx: &mut App,
) {
    // In the window of the project, with its documents (UI-8).
    let here = services.window;
    if let Some(shared) = &services.language {
        super::windows::add_commands(here, shared, cx);
    }
    type Action = fn(&mut Assist, &mut Window, &mut Context<Assist>);
    let commands: [(&str, Action); 15] = [
        (COMPLETE, |assist, window, cx| {
            assist.ask_completion(None, window, cx)
        }),
        (PARAMETER_INFO, |assist, window, cx| {
            assist.ask_signature(SignatureReason::Asked, window, cx);
        }),
        (QUICK_DOCUMENTATION, |assist, window, cx| {
            assist.ask_hover(window, cx)
        }),
        (GO_TO_DECLARATION, |assist, window, cx| {
            assist.go_to(Target::Declaration, window, cx)
        }),
        (GO_TO_IMPLEMENTATION, |assist, window, cx| {
            assist.go_to(Target::Implementation, window, cx)
        }),
        (GO_TO_TYPE_DECLARATION, |assist, window, cx| {
            assist.go_to(Target::TypeDefinition, window, cx)
        }),
        (FIND_USAGES, |assist, window, cx| {
            assist.find_usages(window, cx)
        }),
        (SHOW_USAGES, |assist, window, cx| {
            assist.go_to(Target::Usages, window, cx)
        }),
        (RENAME, |assist, window, cx| assist.start_rename(window, cx)),
        (SHOW_INTENTIONS, |assist, window, cx| {
            assist.show_actions(window, cx)
        }),
        (OPTIMIZE_IMPORTS, |assist, window, cx| {
            assist.optimize_imports(window, cx)
        }),
        (REFORMAT, |assist, window, cx| assist.reformat(window, cx)),
        (NEXT_ERROR, |assist, window, cx| {
            assist.next_problem(true, window, cx)
        }),
        (PREVIOUS_ERROR, |assist, window, cx| {
            assist.next_problem(false, window, cx)
        }),
        (SHOW_ERROR_DESCRIPTION, |assist, _, cx| {
            assist.describe_problem(cx)
        }),
    ];
    for (id, action) in commands {
        let services = services.clone();
        let tabs = tabs.clone();
        let command = move |_, window: &mut Window, cx: &mut App| {
            // A key in a field of the tab is the field's, as the ones of the actions of the editor.
            if crate::actions::key_is_for_a_field(&tabs, window, cx) {
                commands::pass_key(cx);
                return Ok(());
            }
            let assist = services.active().and_then(|document| of(&document, cx));
            if let Some(assist) = assist {
                assist.update(cx, |assist, cx| action(assist, window, cx));
            }
            Ok(())
        };
        commands::add_window_command(here, id, command, cx);
    }
}

/// The assistants of the documents.
#[derive(Default)]
struct Assists(HashMap<EntityId, WeakEntity<Assist>>);

impl Global for Assists {}

/// The assistant of a document, if a view of it made one.
pub fn of(document: &Entity<Document>, cx: &App) -> Option<Entity<Assist>> {
    let assists = cx.try_global::<Assists>()?;
    assists.0.get(&document.entity_id())?.upgrade()
}

/// The assistant of a document, made the first time a view of it needs it.
pub fn assist(document: &Entity<Document>, window: &mut Window, cx: &mut App) -> Entity<Assist> {
    if let Some(assist) = of(document, cx) {
        return assist;
    }
    let assist = cx.new(|cx| Assist::new(document, window, cx));
    // The services of the language of its own project.
    let language = document.read(cx).services().language.clone();
    if let Some(shared) = language {
        let id = assist.entity_id();
        super::windows::connect_assist(id, shared, cx);
        cx.observe_release(&assist, move |_, cx| {
            super::windows::disconnect_assist(id, cx);
        })
        .detach();
    }
    assist.update(cx, |assist, cx| assist.mark_problems(cx));
    let id = document.entity_id();
    cx.default_global::<Assists>()
        .0
        .insert(id, assist.downgrade());
    cx.observe_release(document, move |_, cx| {
        cx.default_global::<Assists>().0.remove(&id);
    })
    .detach();
    assist
}

/// The keys the assistant takes while it shows something: before the editor gets them.
pub fn keys(view: Stateful<Div>, assist: &Entity<Assist>) -> Stateful<Div> {
    let taken = |assist: &Entity<Assist>, cx: &mut App, key: Key| {
        let taken = assist.update(cx, |assist, cx| assist.key(key, cx));
        if taken {
            cx.stop_propagation();
        }
    };
    let (up, down, enter, tab, escape) = (
        assist.clone(),
        assist.clone(),
        assist.clone(),
        assist.clone(),
        assist.clone(),
    );
    view.capture_action(move |_: &MoveUp, _, cx| taken(&up, cx, Key::Up))
        .capture_action(move |_: &MoveDown, _, cx| taken(&down, cx, Key::Down))
        .capture_action(move |action: &Enter, window, cx| {
            if !action.secondary && !action.shift {
                let taken = enter.update(cx, |assist, cx| assist.enter(window, cx));
                if taken {
                    cx.stop_propagation();
                }
            }
        })
        .capture_action(move |_: &IndentInline, window, cx| {
            let taken = tab.update(cx, |assist, cx| assist.accept(true, window, cx));
            if taken {
                cx.stop_propagation();
            }
        })
        .capture_action(move |_: &Escape, window, cx| {
            let taken = escape.update(cx, |assist, cx| assist.escape(window, cx));
            if taken {
                cx.stop_propagation();
            }
        })
}

#[derive(Clone, Copy)]
enum Key {
    Up,
    Down,
}

/// Cmd+click and Cmd+Alt+click on the text (docs/decisions/0016; Ctrl on Windows and Linux): the caret goes
/// where the pointer is, and the command of the gesture runs as from its keys and from the menu, Go to
/// Declaration and Go to Implementation. The editor of gpui-kit takes the press first: a plain click places
/// the caret, a click on the name it underlined while Cmd was held comes to `Clicking::show` and leaves the
/// caret, Alt adds a caret where the pointer is. Then this, the parent of the editor, in the bubble phase.
pub fn clicks(view: Stateful<Div>, assist: &Entity<Assist>) -> Stateful<Div> {
    let (before, after) = (assist.clone(), assist.clone());
    view.capture_any_mouse_down(move |event, _, cx| {
        if Gesture::of(event, cx).is_some() {
            before.update(cx, |assist, cx| assist.press_begins(cx));
        }
    })
    .on_mouse_down(MouseButton::Left, move |event, window, cx| {
        let Some(gesture) = Gesture::of(event, cx) else {
            return;
        };
        let command = after.update(cx, |assist, cx| assist.pressed(gesture, cx));
        window.dispatch_action(Box::new(commands::RunCommand::new(command)), cx);
    })
}

/// What a press of the left button with the secondary key asks for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Gesture {
    Declaration,
    Implementation,
}

impl Gesture {
    fn of(event: &MouseDownEvent, cx: &App) -> Option<Self> {
        let modifiers = event.modifiers;
        let one = event.button == MouseButton::Left && event.click_count == 1;
        if !one || !modifiers.secondary(cx) || modifiers.shift {
            return None;
        }
        Some(match modifiers.alt {
            true => Self::Implementation,
            false => Self::Declaration,
        })
    }
}

pub struct Assist {
    pub(super) document: WeakEntity<Document>,
    pub(super) editor: Entity<EditorState>,
    pub(super) calls: Calls,
    list: Option<Shown>,
    /// The question in flight and the version it is about; dropping it cancels it.
    asking: Option<(u32, Task<()>)>,
    /// The details of the chosen item: which one, for which version.
    resolving: Option<(usize, u32, Task<()>)>,
    signature: Option<SignatureHelp>,
    /// The question about the signature and the version it is about.
    asking_signature: Option<(u32, Task<()>)>,
    asking_hover: Option<Task<()>>,
    /// What the last edit of the user typed at the caret, until the document has told it.
    typed: Option<String>,
    /// Where the caret was: a move of it moves the signature.
    pub(super) caret: usize,
    /// The tools of step 7: a list at the caret, the field of a new name, what a tool said, the question
    /// on its way.
    pub(super) pick: Option<tools::Pick>,
    pub(super) renaming: Option<tools::Renaming>,
    pub(super) note: Option<tools::Note>,
    pub(super) asking_tool: Option<Task<()>>,
    /// The problems of the document that are marked, and the faded and struck out names.
    pub(super) problems: Vec<webcyclone_core::api::diagnostics::Diagnostic>,
    pub(super) marks: Option<gpui_kit::component::input::TextDecorationCollection>,
    /// Cmd+click and Cmd+Alt+click: what the editor said about the press (`clicks`).
    clicking: Rc<tools::Clicking>,
    _following: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl Assist {
    fn new(document: &Entity<Document>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let (editor, calls) = {
            let document = document.read(cx);
            (document.editor().clone(), document.services().calls.clone())
        };
        let hovering = Hovering {
            document: document.downgrade(),
            calls: calls.clone(),
        };
        let clicking = Rc::new(tools::Clicking {
            document: document.downgrade(),
            calls: calls.clone(),
            root: document
                .read(cx)
                .services()
                .paths
                .root()
                .display()
                .to_string(),
            asked: Default::default(),
            clicked: Default::default(),
            before: Default::default(),
        });
        let (provider, shown) = (clicking.clone(), clicking.clone());
        editor.update(cx, |editor, _| {
            let lsp = editor.lsp_mut();
            lsp.hover_provider = Some(Rc::new(hovering));
            lsp.definition_provider = Some(provider);
            lsp.show_document = Some(Rc::new(move |_, _, _| shown.show()));
        });
        // The problems follow the store of the core, the one of the project of the document.
        let shared = document.read(cx).services().language.clone();
        let following = shared.map(|shared| {
            let mut updates = shared.diagnostics.subscribe();
            let path = document.read(cx).name().to_owned();
            cx.spawn(async move |this, cx| {
                while let Some(paths) = updates.next().await {
                    let ours = paths.iter().any(|changed| *changed == path);
                    if ours && this.update(cx, |this, cx| this.mark_problems(cx)).is_err() {
                        return;
                    }
                }
            })
        });
        let subscriptions = vec![
            cx.subscribe(&editor, Self::on_edits),
            cx.subscribe_in(document, window, Self::on_document),
            cx.observe_in(&editor, window, Self::on_editor),
        ];
        let caret = editor.read(cx).cursor();
        Self {
            document: document.downgrade(),
            editor,
            calls,
            list: None,
            asking: None,
            resolving: None,
            signature: None,
            asking_signature: None,
            asking_hover: None,
            typed: None,
            caret,
            pick: None,
            renaming: None,
            note: None,
            asking_tool: None,
            problems: Vec::new(),
            marks: None,
            clicking,
            _following: following,
            _subscriptions: subscriptions,
        }
    }

    /// The labels of the items shown, in order; empty when the list is closed.
    pub fn completion_labels(&self) -> Vec<String> {
        let Some(list) = &self.list else {
            return Vec::new();
        };
        let visible = list.visible.iter();
        visible
            .map(|index| list.items[*index].item.label.clone())
            .collect()
    }

    pub fn chosen_label(&self) -> Option<String> {
        let list = self.list.as_ref()?;
        Some(list.chosen()?.item.label.clone())
    }

    /// The documentation of the chosen item, once the provider told it.
    pub fn chosen_documentation(&self) -> Option<String> {
        let list = self.list.as_ref()?;
        let (_, details) = list.chosen()?.details.as_ref()?;
        details.documentation.clone()
    }

    /// What the provider said about the chosen item besides the documentation: `Add import from "./a"`.
    pub fn chosen_detail(&self) -> Option<String> {
        let list = self.list.as_ref()?;
        let (_, details) = list.chosen()?.details.as_ref()?;
        details.detail.clone()
    }

    /// Whether the details of the chosen item are about the text as it is now: only then Enter and Tab put
    /// in what they add, its import. After a key the item is asked about again, and until the answer comes
    /// the details of the text before stay next to the list ([`Self::chosen_detail`]).
    pub fn chosen_details_are_current(&self, cx: &App) -> bool {
        let Some((_, record)) = self.record(cx) else {
            return false;
        };
        let list = self.list.as_ref();
        let details = list
            .and_then(|list| list.chosen())
            .and_then(|item| item.details.as_ref());
        details.is_some_and(|(version, _)| *version == record.version)
    }

    /// The label of the signature shown and the part of it that is the active parameter, in bytes.
    pub fn signature(&self) -> Option<(String, Option<Offsets<usize>>)> {
        let help = self.signature.as_ref()?;
        let signature = help.signatures.get(help.active_signature as usize)?;
        let active = help
            .active_parameter
            .and_then(|active| signature.parameters.get(active as usize));
        let span = active.map(|parameter| {
            let label = &signature.label;
            let offset = |unit| positions::offset(label, Position::new(0, unit));
            offset(parameter.label.start)..offset(parameter.label.end)
        });
        Some((signature.label.clone(), span))
    }

    /// A press with the secondary key begins: what the editor shows before it takes the press.
    fn press_begins(&mut self, cx: &App) {
        self.clicking.clicked.set(None);
        let selected = self.editor.read(cx).selected_ranges().into_iter();
        *self.clicking.before.borrow_mut() = selected.map(|(range, _)| range).collect();
    }

    /// The editor took the press: the caret goes where the pointer was, the only one, and the document is
    /// the one the user is in. The command of the gesture comes back.
    fn pressed(&mut self, gesture: Gesture, cx: &mut Context<Self>) -> &'static str {
        let before = std::mem::take(&mut *self.clicking.before.borrow_mut());
        let at = match gesture {
            // On the underlined name the editor did not move; otherwise it placed the caret.
            Gesture::Declaration => self.clicking.clicked.take(),
            // The caret that the editor added; none when the press was in a selection that was there.
            Gesture::Implementation => {
                let selected = self.editor.read(cx).selected_ranges().into_iter();
                let mut added = selected.map(|(range, _)| range);
                let added = added.find(|range| range.is_empty() && !before.contains(range));
                Some(added.map_or_else(|| self.editor.read(cx).cursor(), |range| range.start))
            }
        };
        if let Some(at) = at {
            self.editor
                .update(cx, |editor, cx| editor.set_selected_range(at..at, cx));
        }
        if let Some(document) = self.document.upgrade() {
            document.update(cx, |document, cx| document.activate(cx));
        }
        match gesture {
            Gesture::Declaration => GO_TO_DECLARATION,
            Gesture::Implementation => GO_TO_IMPLEMENTATION,
        }
    }

    pub(super) fn record(&self, cx: &App) -> Option<(Entity<Document>, DocumentRecord)> {
        let document = self.document.upgrade()?;
        let record = document.read(cx).record();
        Some((document, record))
    }

    // What the user does.

    /// The edits of the editor: what was typed at the caret, for the moment the document tells it.
    fn on_edits(
        &mut self,
        editor: Entity<EditorState>,
        event: &InputEditsEvent,
        cx: &mut Context<Self>,
    ) {
        let editor = editor.read(cx);
        let caret = editor.cursor();
        let typed = event.edits().last().and_then(|(edit, after)| {
            let is_insertion =
                edit.old_end_byte == edit.start_byte && edit.new_end_byte > edit.start_byte;
            // The caret may be inside what went in: a bracket the editor closed by itself.
            let at_caret = edit.start_byte < caret && caret <= edit.new_end_byte;
            // Several carets make several edits: nothing is typed then.
            (is_insertion && at_caret && event.edits().len() == 1)
                .then(|| after.slice(edit.start_byte..caret).to_string())
        });
        self.typed = typed;
    }

    /// The document has told the plugins about the change: now a question comes after it.
    fn on_document(
        &mut self,
        _: &Entity<Document>,
        update: &DocumentUpdate,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let DocumentUpdate::Changed { .. } = update;
        let typed = self.typed.take();
        // About the text before: a list of places or actions, what a tool said, the marked problems (the
        // editor clears its marks itself).
        self.pick = None;
        self.note = None;
        self.problems.clear();
        self.editor
            .update(cx, |editor, cx| editor.clear_hover_state(cx));
        let caret = self.editor.read(cx).cursor();
        self.caret = caret;
        // The language of now: a plugin of a language may have come or gone since the tab opened (PL-11).
        let language = self.document.upgrade();
        let language = language.map(|document| document.read(cx).language_id());
        let language = language.unwrap_or_default();
        let completion_triggers = self.calls.triggers(&language, Feature::Completion);
        let signature_triggers = self.calls.triggers(&language, Feature::Signatures);
        let last = typed.as_deref().and_then(|typed| typed.chars().last());
        let goes_on = typed
            .as_deref()
            .is_some_and(|typed| typed.chars().all(is_part_of_a_name));

        // The list.
        if self.list.is_some() {
            if !self.refine(cx) {
                self.close_list(cx);
            } else if self.list.as_ref().is_some_and(|list| list.incomplete) {
                self.ask_completion(None, window, cx);
            } else {
                self.drop_old_question(cx);
            }
        }
        let while_typing = self.document.upgrade().is_none_or(|document| {
            let settings = &document.read(cx).services().settings;
            let value = settings.get(COMPLETE_WHILE_TYPING.into());
            !matches!(value, Ok(Value::Boolean(false)))
        });
        if self.list.is_none() {
            let trigger = last
                .map(String::from)
                .filter(|last| completion_triggers.contains(last));
            if while_typing && trigger.is_some() {
                self.ask_completion(trigger, window, cx);
            } else if while_typing && goes_on {
                self.ask_completion(None, window, cx);
            } else {
                self.drop_old_question(cx);
            }
        }

        // The signature.
        let trigger = last
            .map(String::from)
            .filter(|last| signature_triggers.contains(last));
        match trigger {
            Some(trigger) => self.ask_signature(SignatureReason::Typed(trigger), window, cx),
            // Shown, or about to be: the answer about the text before would be dropped.
            None if self.signature.is_some() || self.asks_signature_of_another_text(cx) => {
                self.ask_signature(SignatureReason::Moved, window, cx)
            }
            None => {}
        }
    }

    /// The caret moved without an edit: the list is for another place, the signature may be another.
    fn on_editor(
        &mut self,
        editor: Entity<EditorState>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let caret = editor.read(cx).cursor();
        if caret == self.caret {
            return;
        }
        self.caret = caret;
        let is_in_word = self.list.as_ref().is_some_and(|list| caret >= list.start);
        if self.list.is_some() && (!is_in_word || !self.refine(cx)) {
            self.close_list(cx);
        }
        if self.signature.is_some() {
            self.ask_signature(SignatureReason::Moved, window, cx);
        }
    }

    fn key(&mut self, key: Key, cx: &mut Context<Self>) -> bool {
        match key {
            Key::Up | Key::Down => {
                let step = if matches!(key, Key::Up) { -1 } else { 1 };
                if self.move_pick(step, cx) {
                    return true;
                }
                let Some(list) = self.list.as_mut() else {
                    return false;
                };
                list.move_by(if matches!(key, Key::Up) { -1 } else { 1 });
                self.resolve_chosen(cx);
                cx.notify();
                true
            }
        }
    }

    /// Escape: what is shown at the caret goes. `false` when nothing was.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let had = self.list.is_some() || self.signature.is_some();
        self.close_list(cx);
        self.signature = None;
        self.asking_signature = None;
        self.editor
            .update(cx, |editor, cx| editor.clear_hover_state(cx));
        let tools = self.close_tools(window, cx);
        cx.notify();
        had || tools
    }

    /// Enter: the new name, the choice of a list, the item of the completion list.
    fn enter(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.renaming.is_some() {
            self.finish_rename(window, cx);
            return true;
        }
        if self.choose(window, cx) {
            return true;
        }
        self.accept(false, window, cx)
    }

    // The completion list.

    /// The answer to a question about a text that is gone is of no use: the question is cancelled.
    fn drop_old_question(&mut self, cx: &mut Context<Self>) {
        let version = self
            .document
            .upgrade()
            .map(|document| document.read(cx).version());
        if self
            .asking
            .as_ref()
            .is_some_and(|(asked, _)| Some(*asked) != version)
        {
            self.asking = None;
        }
    }

    /// Asks for the list at the caret. The answer replaces the list if the text is still the one asked
    /// about.
    pub(crate) fn ask_completion(
        &mut self,
        trigger: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((document, record)) = self.record(cx) else {
            return;
        };
        let editor = self.editor.read(cx);
        if editor.selected_ranges().len() > 1 {
            return; // one caret only: docs/decisions/0025
        }
        let caret = editor.cursor();
        let word_start = word_start(editor.text(), caret);
        let position = document.read(cx).position(caret);
        let Ok(request) = self.calls.complete(&record, position, trigger) else {
            self.asking = None;
            return; // no provider for the language
        };
        let version = record.version;
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.asking = None;
                let Some(document) = this.document.upgrade() else {
                    return;
                };
                if document.read(cx).version() != version {
                    return; // the text is another one: a newer question is on its way
                }
                match answer {
                    Ok(Some(answer)) => {
                        let document = document.read(cx);
                        let offsets = |range: webcyclone_core::api::text::Range| {
                            document.offset(range.start)..document.offset(range.end)
                        };
                        let list =
                            Shown::new(answer.provider, version, word_start, answer.value, offsets);
                        this.list = Some(list);
                        // Refined for what was typed meanwhile; the chosen item is asked about.
                        if !this.refine(cx) {
                            this.close_list(cx);
                        }
                    }
                    Ok(None) | Err(_) => this.close_list(cx),
                }
                cx.notify();
            });
        });
        self.asking = Some((version, task));
    }

    /// Refines the list for the text between its start and the caret. `false` when it has to close.
    fn refine(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(list) = self.list.as_mut() else {
            return false;
        };
        let editor = self.editor.read(cx);
        let caret = editor.cursor();
        if caret < list.start || editor.selected_ranges().len() > 1 {
            return false;
        }
        let query = editor.text().slice(list.start..caret).to_string();
        if !query.chars().all(is_part_of_a_name) {
            return false;
        }
        let stays = list.refine(&query);
        cx.notify();
        if stays {
            self.resolve_chosen(cx);
        }
        stays
    }

    fn close_list(&mut self, cx: &mut Context<Self>) {
        if self.list.take().is_some() {
            cx.notify();
        }
        self.asking = None;
        self.resolving = None;
    }

    /// Asks for the details of the chosen item: its documentation and the imports it adds. One question at
    /// a time; another item cancels it.
    fn resolve_chosen(&mut self, cx: &mut Context<Self>) {
        let Some((_, record)) = self.record(cx) else {
            return;
        };
        let Some(list) = self.list.as_ref() else {
            return;
        };
        let Some(index) = list.chosen_index() else {
            return;
        };
        let has = list.items[index]
            .details
            .as_ref()
            .is_some_and(|(version, _)| *version == record.version);
        let asks = self
            .resolving
            .as_ref()
            .is_some_and(|(asked, version, _)| *asked == index && *version == record.version);
        if has || asks {
            return;
        }
        let data = list.items[index].item.data.clone();
        let Ok(request) = self
            .calls
            .resolve_completion(&list.provider, &record, &data)
        else {
            return;
        };
        let version = record.version;
        let task = cx.spawn(async move |this, cx| {
            let details = request.await;
            let _ = this.update(cx, |this, cx| {
                this.resolving = None;
                let Ok(details) = details else {
                    return;
                };
                if let Some(item) = this
                    .list
                    .as_mut()
                    .and_then(|list| list.items.get_mut(index))
                {
                    item.details = Some((version, details));
                }
                cx.notify();
            });
        });
        self.resolving = Some((index, version, task));
    }

    /// Enter inserts the chosen item, Tab puts it in the place of the word, with the imports it adds in one
    /// step of undo. The details are asked for when an item is chosen; if they are not there yet, the item
    /// goes in without its imports: the keystroke does not wait. `false` when there is no list.
    fn accept(&mut self, replace: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.list.is_none() {
            return false;
        }
        let Some((document, _)) = self.record(cx) else {
            return false;
        };
        let ready = self.chosen_details_are_current(cx);
        self.apply(replace, ready, &document, window, cx);
        true
    }

    fn apply(
        &mut self,
        replace: bool,
        with_details: bool,
        document: &Entity<Document>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(list) = self.list.take() else {
            return;
        };
        let editor = self.editor.read(cx);
        let caret = editor.cursor();
        let word_end = word_end(editor.text(), caret);
        let version = document.read(cx).version();
        let Some((range, new_text)) = list.edit(version, caret, word_end, replace) else {
            return;
        };
        let mut edits = vec![(range.clone(), new_text.clone())];
        let details = list
            .chosen()
            .and_then(|item| item.details.as_ref())
            .filter(|_| with_details);
        if let Some((_, details)) = details {
            let document = document.read(cx);
            for edit in &details.additional_edits {
                let offsets = document.offset(edit.range.start)..document.offset(edit.range.end);
                edits.push((offsets, edit.new_text.clone()));
            }
        }
        self.resolving = None;
        self.asking = None;
        // Where the caret goes: after the new text, moved by what the other edits did before it.
        let before: isize = edits[1..]
            .iter()
            .filter(|(offsets, _)| offsets.end <= range.start)
            .map(|(offsets, text)| text.len() as isize - offsets.len() as isize)
            .sum();
        let caret = (range.start as isize + before) as usize + new_text.len();
        let changed = document.update(cx, |document, cx| document.edit(edits, None, window, cx));
        if let Ok(Some(change)) = changed {
            let document = document.read(cx);
            document
                .services()
                .tell(document.language(), DocumentEvent::Changed(change));
        }
        self.editor
            .update(cx, |editor, cx| editor.set_selected_range(caret..caret, cx));
        self.caret = self.editor.read(cx).cursor();
        // The signature of the call that the item may have started.
        if self.signature.is_some() {
            self.ask_signature(SignatureReason::Moved, window, cx);
        }
        cx.notify();
    }

    // The signature.

    pub(crate) fn ask_signature(
        &mut self,
        reason: SignatureReason,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((document, record)) = self.record(cx) else {
            return;
        };
        let caret = self.editor.read(cx).cursor();
        let position = document.read(cx).position(caret);
        let Ok(request) = self.calls.signatures(&record, position, reason) else {
            return;
        };
        let version = record.version;
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.asking_signature = None;
                let is_current = this
                    .document
                    .upgrade()
                    .is_some_and(|document| document.read(cx).version() == version);
                if !is_current {
                    return;
                }
                this.signature = match answer {
                    Ok(Some(answer)) => Some(answer.value),
                    Ok(None) | Err(_) => None,
                };
                cx.notify();
            });
        });
        self.asking_signature = Some((version, task));
    }

    /// A question on its way about the text before: its answer would be dropped.
    fn asks_signature_of_another_text(&self, cx: &App) -> bool {
        let version = self
            .document
            .upgrade()
            .map(|document| document.read(cx).version());
        let asking = self.asking_signature.as_ref();
        asking.is_some_and(|(asked, _)| Some(*asked) != version)
    }

    // The hover from the keyboard.

    pub(crate) fn ask_hover(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((document, record)) = self.record(cx) else {
            return;
        };
        let caret = self.editor.read(cx).cursor();
        let position = document.read(cx).position(caret);
        let Ok(request) = self.calls.hover(&record, position) else {
            return;
        };
        let version = record.version;
        self.asking_hover = Some(cx.spawn_in(window, async move |this, cx| {
            let answer = request.await;
            let _ = this.update_in(cx, |this, _, cx| {
                this.asking_hover = None;
                let Some(document) = this.document.upgrade() else {
                    return;
                };
                let document = document.read(cx);
                if document.version() != version {
                    return;
                }
                let Ok(Some(answer)) = answer else {
                    return;
                };
                let range = match answer.value.range {
                    Some(range) => document.offset(range.start)..document.offset(range.end),
                    None => word_start(document.text(), caret)..word_end(document.text(), caret),
                };
                let hover = lsp_hover(&answer.value.contents);
                this.editor
                    .update(cx, |editor, cx| editor.present_hover(range, hover, cx));
            });
        }));
    }
}

/// The bytes where the word at the caret starts and ends.
fn word_start(text: &Rope, caret: usize) -> usize {
    let before: usize = text
        .chars_at(caret)
        .reversed()
        .take_while(|character| is_part_of_a_name(*character))
        .map(char::len_utf8)
        .sum();
    caret - before
}

fn word_end(text: &Rope, caret: usize) -> usize {
    let after: usize = text
        .chars_at(caret)
        .take_while(|character| is_part_of_a_name(*character))
        .map(char::len_utf8)
        .sum();
    caret + after
}

fn lsp_hover(markdown: &str) -> lsp_types::Hover {
    lsp_types::Hover {
        contents: lsp_types::HoverContents::Markup(lsp_types::MarkupContent {
            kind: lsp_types::MarkupKind::Markdown,
            value: markdown.to_owned(),
        }),
        range: None,
    }
}

/// The hover under the pointer: the editor asks after its delay, and drops the task when the pointer goes on.
struct Hovering {
    document: WeakEntity<Document>,
    calls: Calls,
}

impl HoverProvider for Hovering {
    fn hover(
        &self,
        _text: &Rope,
        offset: usize,
        _window: &mut Window,
        cx: &mut App,
    ) -> Task<gpui_kit::Result<Option<lsp_types::Hover>>> {
        let Some(document) = self.document.upgrade() else {
            return Task::ready(Ok(None));
        };
        let (record, position) = {
            let document = document.read(cx);
            (document.record(), document.position(offset))
        };
        let Ok(request) = self.calls.hover(&record, position) else {
            return Task::ready(Ok(None));
        };
        cx.spawn(async move |_| {
            let answer = request.await.ok().flatten();
            Ok(answer.map(|answer| lsp_hover(&answer.value.contents)))
        })
    }
}

// The views.

impl Render for Assist {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut popups = Vec::new();
        if self.list.is_some() {
            let this = cx.entity().downgrade();
            let build = move |window: &mut Window, cx: &mut App| {
                this.upgrade()
                    .map(|this| this.update(cx, |this, cx| this.list_view(window, cx)))
                    .unwrap_or_else(|| div().into_any_element())
            };
            popups.push(
                deferred(CaretPopup::new(self.editor.downgrade(), Side::Below, build))
                    .with_priority(1)
                    .into_any_element(),
            );
        }
        if self.signature.is_some() {
            let this = cx.entity().downgrade();
            let build = move |window: &mut Window, cx: &mut App| {
                this.upgrade()
                    .map(|this| this.update(cx, |this, cx| this.signature_view(window, cx)))
                    .unwrap_or_else(|| div().into_any_element())
            };
            popups.push(
                deferred(CaretPopup::new(self.editor.downgrade(), Side::Above, build))
                    .with_priority(1)
                    .into_any_element(),
            );
        }
        // The tools of step 7.
        type View = fn(&mut Assist, &mut Context<Assist>) -> gpui_kit::AnyElement;
        let tools: [(bool, Side, View); 3] = [
            (self.pick.is_some(), Side::Below, Assist::pick_view),
            (self.renaming.is_some(), Side::Below, Assist::rename_view),
            (self.note.is_some(), Side::Above, Assist::note_view),
        ];
        for (shown, side, view) in tools {
            if !shown {
                continue;
            }
            let this = cx.entity().downgrade();
            let build = move |_: &mut Window, cx: &mut App| {
                this.upgrade()
                    .map(|this| this.update(cx, view))
                    .unwrap_or_else(|| div().into_any_element())
            };
            popups.push(
                deferred(CaretPopup::new(self.editor.downgrade(), side, build))
                    .with_priority(2)
                    .into_any_element(),
            );
        }
        div().children(popups)
    }
}

impl Assist {
    fn list_view(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let Some(list) = self.list.as_ref() else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let rows = list.rows();
        let items = list.visible[rows.clone()]
            .iter()
            .enumerate()
            .map(|(row, index)| {
                let at = rows.start + row;
                let item = &list.items[*index].item;
                let is_chosen = at == list.selected;
                let highlights = completion::matched(&item.label, &list.query)
                    .into_iter()
                    .map(|range| {
                        let style = HighlightStyle {
                            font_weight: Some(FontWeight::BOLD),
                            color: Some(theme.blue),
                            ..HighlightStyle::default()
                        };
                        (range, style)
                    });
                let label = StyledText::new(SharedString::from(item.label.clone()))
                    .with_highlights(highlights.collect::<Vec<_>>());
                let this = cx.entity().downgrade();
                div()
                    .id(("completion-item", at))
                    .test_support()
                    .aria_label(SharedString::from(item.label.clone()))
                    .flex()
                    .gap_2()
                    .px_2()
                    .h(px(22.))
                    .items_center()
                    .rounded(theme.radius)
                    .when(is_chosen, |row| {
                        row.bg(theme.accent).text_color(theme.accent_foreground)
                    })
                    .when(item.deprecated, |row| row.line_through())
                    .child(div().flex_1().child(label))
                    .children(
                        item.detail
                            .clone()
                            .map(|detail| div().text_color(theme.muted_foreground).child(detail)),
                    )
                    .children(
                        item.origin
                            .clone()
                            .map(|origin| div().text_color(theme.muted_foreground).child(origin)),
                    )
                    .on_mouse_down(gpui_kit::MouseButton::Left, move |_, window, cx| {
                        let _ = this.update(cx, |this, cx| {
                            if let Some(list) = this.list.as_mut() {
                                list.selected = at;
                            }
                            this.accept(false, window, cx);
                        });
                    })
            });
        // What the details said: the import that comes with the item, its documentation.
        let detail = self.chosen_detail();
        let documentation = self.chosen_documentation();
        let side = (detail.is_some() || documentation.is_some()).then_some((detail, documentation));
        div()
            .flex()
            .gap_1()
            .items_start()
            .child(
                div()
                    .id(COMPLETION_LIST_ID)
                    .test_support()
                    .occlude()
                    .bg(theme.popover)
                    .text_color(theme.popover_foreground)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(theme.radius)
                    .shadow_md()
                    .text_size(webcyclone_ui::look::TEXT_SIZE)
                    .p_1()
                    .min_w(px(160.))
                    .max_w(px(480.))
                    .children(items),
            )
            .children(side.map(|(detail, documentation)| {
                div()
                    .id(COMPLETION_DOCUMENTATION_ID)
                    .test_support()
                    .occlude()
                    .bg(theme.popover)
                    .text_color(theme.popover_foreground)
                    .border_1()
                    .border_color(theme.border)
                    .rounded(theme.radius)
                    .shadow_md()
                    .text_size(webcyclone_ui::look::TEXT_SIZE)
                    .p_2()
                    .w(px(360.))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .children(
                        detail.map(|detail| div().text_color(theme.muted_foreground).child(detail)),
                    )
                    .children(documentation.map(|documentation| {
                        TextView::markdown("completion-documentation-text", documentation)
                    }))
            }))
            .into_any_element()
    }

    fn signature_view(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let Some((label, active)) = self.signature() else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        let help = self.signature.as_ref();
        let count = help.map_or(0, |help| help.signatures.len());
        let chosen = help.map_or(0, |help| help.active_signature as usize);
        let documentation = help
            .and_then(|help| help.signatures.get(chosen))
            .and_then(|signature| signature.documentation.clone());
        let highlights = active.into_iter().map(|range| {
            let style = HighlightStyle {
                font_weight: Some(FontWeight::BOLD),
                color: Some(theme.blue),
                ..HighlightStyle::default()
            };
            (range, style)
        });
        let text = StyledText::new(SharedString::from(label.clone()))
            .with_highlights(highlights.collect::<Vec<_>>());
        div()
            .id(SIGNATURE_ID)
            .test_support()
            .aria_label(SharedString::from(label))
            .occlude()
            .bg(theme.popover)
            .text_color(theme.popover_foreground)
            .border_1()
            .border_color(theme.border)
            .rounded(theme.radius)
            .shadow_md()
            .text_size(webcyclone_ui::look::TEXT_SIZE)
            .px_2()
            .py_1()
            .max_w(px(640.))
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .when(count > 1, |row| {
                        row.child(div().text_color(theme.muted_foreground).child(
                            t!("assist.overload", number = chosen + 1, count = count).into_owned(),
                        ))
                    })
                    .child(text),
            )
            .children(
                documentation.map(|documentation| {
                    TextView::markdown("signature-documentation", documentation)
                }),
            )
            .into_any_element()
    }
}

/// What the tests of other crates read.
impl Assist {
    pub fn is_completion_shown(&self) -> bool {
        self.list.is_some()
    }

    pub fn is_signature_shown(&self) -> bool {
        self.signature.is_some()
    }
}
