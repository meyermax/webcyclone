//! The refactorings (stage N, docs/decisions/0187): the dialogs of Rename and Move of a file (N17), a name for an
//! expression (N18), Refactor This and what Rename asks (N46), what else is extracted from the code (N47),
//! Safe Delete (N50), Inline and the conversions of exports, imports and variables (N48), Move of what a file declares
//! (N19), and the exchange of files with other programs (U33, 0189).

use webcyclone_core::api::{
    commands::Command,
    manifest::Contribution,
    menus::{Menu, MenuItem},
};

use super::Part;
use crate::{
    editor::{
        files::outside,
        groups, plugin,
        refactor::{
            asked::{self, Dialog, MENU_GROUP},
            choice::{self, Choice},
            conversions, declarations, delete, destructure,
            dragged::{self, Aim},
            exports, extract,
            form::Form,
            form_view,
            in_place::{self, Naming},
            inline,
            introduce::{self, Becomes},
            server_types::Waiting,
            signature::{changing, former::Watched, object},
            symbol::Besides,
            this, view, whole_imports,
        },
    },
    key_contexts,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The dialog that is open.
    pub dialog: Option<Dialog>,
    /// The row of the window Project that what is dragged is over (N17, U11).
    pub aim: Option<Aim>,
    /// The list at the caret that a refactoring asks with (N18).
    pub choice: Option<Choice>,
    /// The words that the person declared names with, the last one at the end (N18).
    pub words: Vec<&'static str>,
    /// The last function that a refactoring made got a documentation (N47).
    pub is_documented: bool,
    /// The dialog of a refactoring of the code (N46).
    pub form: Option<Form>,
    /// What the last Rename looked for besides the code (N46).
    pub besides: Besides,
    /// The last Safe Delete looked into the comments and the strings too (N50).
    pub deletes_by_mentions: bool,
    /// The refactoring that waits for types, and how many asked for them so far (N47).
    pub waiting: Option<Waiting>,
    pub questions: u64,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    /// The new name that the person types (N18).
    pub naming: Option<Naming>,
    /// The signature that the person changes in the text (N49).
    pub watched: Watched,
}

pub(super) const PART: Part = Part {
    name: "refactor",
    strings: include_str!("../../../locales/editor/refactor.en.toml"),
    contributions,
    run: |s, command, args, tx| {
        if let Some(done) = outside::run(s, command, args, tx) {
            return Some(done);
        }
        if let Some(becomes) = Becomes::by(command) {
            return Some(introduce::introduce(s, becomes));
        }
        if let Some(conversion) = conversions::by(command) {
            return Some(conversions::convert(s, conversion));
        }
        match command {
            exports::CONVERT_EXPORT => return Some(exports::convert(s)),
            object::CONVERT_PARAMETERS => return Some(object::convert(s)),
            extract::METHOD => return Some(extract::method(s)),
            this::REFACTOR_THIS => return Some(this::this(s)),
            delete::SAFE_DELETE => return Some(delete::symbol(s)),
            inline::INLINE => return Some(inline::inline(s)),
            changing::CHANGE_SIGNATURE => return Some(changing::ask(s)),
            changing::UPDATE_USAGES => return Some(changing::update(s)),
            declarations::MOVE_SYMBOL => return Some(declarations::ask(s)),
            _ => {}
        }
        // Undo in the window Project: what was done with the files goes back, never a text that nobody looks at.
        let is_in_a_tool_window = crate::tool_windows::focused_context_keys(s).is_some();
        (command == plugin::UNDO && is_in_a_tool_window).then(|| {
            groups::undo_of_the_files(&mut s.editor);
            Ok(())
        })
    },
    key: |s, event, tx| {
        choice::key(s, event)
            || in_place::key(&mut s.editor, event, tx.key_base())
            || groups::undo_key(&mut s.editor, event)
    },
    poll: |s, now, tx| {
        asked::poll(&mut s.editor);
        dragged::poll(s, now, tx)
    },
    closed: |editor, _| choice::close(editor),
    edited: |tab, change| {
        let (text, saved) = (&tab.snapshot, &tab.saved);
        let replaced = change.replaced.clone();
        let watched = &mut tab.parts.refactor.watched;
        watched.edited(text, saved, replaced, change.inserted);
    },
    came_to_the_front: |editor, _| choice::close(editor),
    text_changed: |editor, id, _| {
        choice::close(editor);
        if let Some(tab) = editor.tab_mut(id) {
            in_place::follow(tab);
        }
    },
    caret_moved: |editor, id| {
        choice::caret_moved(editor, id);
        if let Some(tab) = editor.tab_mut(id) {
            in_place::follow(tab);
        }
    },
    highlights: choice::highlights,
    overlay: |s, cx| {
        let over = [
            view::overlay(s),
            form_view::overlay(s),
            choice::overlay(s, cx),
            in_place::overlay(s, cx),
        ];
        over.into_iter().flatten().collect()
    },
    ..Part::NONE
};

/// The refactorings of the code at the caret, with their orders in the menu. The commands of the files are done by the
/// core and are contributed by `refactor::asked`.
fn contributions() -> Vec<Contribution> {
    let commands = [
        (
            this::REFACTOR_THIS,
            "editor.refactor.commands.refactor_this",
            15,
        ),
        (
            introduce::VARIABLE,
            "editor.refactor.commands.introduce_variable",
            30,
        ),
        (
            introduce::CONSTANT,
            "editor.refactor.commands.introduce_constant",
            31,
        ),
        (
            introduce::FIELD,
            "editor.refactor.commands.introduce_field",
            32,
        ),
        (
            introduce::PARAMETER,
            "editor.refactor.commands.introduce_parameter",
            33,
        ),
        (
            extract::METHOD,
            "editor.refactor.commands.extract_method",
            34,
        ),
        (
            introduce::TYPE_ALIAS,
            "editor.refactor.commands.extract_type_alias",
            35,
        ),
        (
            introduce::INTERFACE,
            "editor.refactor.commands.extract_interface",
            36,
        ),
        (
            changing::CHANGE_SIGNATURE,
            "editor.refactor.commands.change_signature",
            18,
        ),
        (
            declarations::MOVE_SYMBOL,
            "editor.refactor.commands.move_symbol",
            20,
        ),
        (inline::INLINE, "editor.refactor.commands.inline", 50),
        (
            delete::SAFE_DELETE,
            "editor.refactor.commands.safe_delete",
            60,
        ),
    ];
    // The menu of the reference does not have them: they are in Refactor This and in Find Action.
    let conversions = [
        (
            exports::CONVERT_EXPORT,
            "editor.refactor.commands.convert_export",
        ),
        (
            whole_imports::CONVERT_IMPORT,
            "editor.refactor.commands.convert_import",
        ),
        (
            destructure::DESTRUCTURE,
            "editor.refactor.commands.introduce_destructuring",
        ),
        (
            object::CONVERT_PARAMETERS,
            "editor.refactor.commands.convert_parameters",
        ),
        (
            changing::UPDATE_USAGES,
            "editor.refactor.commands.update_usages",
        ),
    ];
    let conversions = conversions.map(|(id, title)| {
        Contribution::from(Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        })
    });
    let contributed = commands.into_iter().flat_map(|(id, title, order)| {
        let command = Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        };
        let item = MenuItem {
            command: id.into(),
            menu: Menu::Editor,
            group: MENU_GROUP,
            order,
        };
        [Contribution::from(command), Contribution::from(item)]
    });
    contributed
        .chain(conversions)
        .chain(outside::contributions())
        .collect()
}
