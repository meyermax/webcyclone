//! The imports, the formatting, what a save does and the code the editor writes itself (N2, N15, N20–N25, N51–N53,
//! docs/decisions/0183).

use rune::Tx;
use rust_i18n::t;
use webcyclone_core::{
    api::{
        commands::{Argument, Command, Parameter},
        errors::ApiError,
        manifest::Contribution,
        settings::{Setting, SettingChoice},
        values::{Value, ValueKind},
    },
    documents::editorconfig::Properties,
};

use super::Part;
use crate::{
    editor::{
        code_view::settings,
        language::tools,
        source::{
            self, Background, aligning, bulk, cleanup,
            generate::{self, parents::Which},
            go_to_test, imports, prepared, prettier, reformat_file, saving, tidy,
        },
    },
    key_contexts,
    window::State,
};

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    pub background: Background,
    /// The unknown names of the text in front (N24).
    pub imports: imports::Imports,
    /// The documents on their way through their steps (N21, N22).
    pub tidying: Vec<tidy::Run>,
    /// The window Reformat File (N21).
    pub reformat_file: reformat_file::Window,
    /// The window of the members to generate (N20, N51).
    pub choosing: Option<generate::choose::Choosing>,
    /// Reformat Code and Optimize Imports of many files (N52).
    pub bulk: bulk::Window,
    /// Code Cleanup (N58).
    pub cleanup: cleanup::Window,
    /// The files of a commit on their way (G40).
    pub prepared: prepared::InWindow,
    /// The last copy, for the imports a paste of it needs (N24).
    pub copied: Option<imports::carried::Copied>,
}

/// What the part keeps for the tab of a document.
#[derive(Default)]
pub struct InTab {
    pub imports: imports::OfTab,
    /// What `.editorconfig` said of the file when it opened (N23).
    pub properties: Properties,
}

pub(super) const PART: Part = Part {
    name: "source",
    strings: include_str!("../../../locales/editor/source.en.toml"),
    contributions,
    run,
    key: |s, event, _| imports::key(&mut s.editor, event) || aligning::key(s, event),
    poll: |s, _, tx| source::poll(s, tx),
    text_changed: imports::text_changed,
    caret_moved: imports::caret_moved,
    overlay: |s, cx| {
        let mut layers = imports::view::view(s, cx);
        layers.extend(reformat_file::view(s));
        layers.extend(generate::choose::view(s));
        layers.extend(bulk::view(s));
        layers.extend(cleanup::view(s));
        layers
    },
    ..Part::NONE
};

/// The commands with the keys of their titles.
const COMMANDS: [(&str, &str); 9] = [
    (generate::GENERATE, "editor.source.commands.generate"),
    (
        generate::IMPLEMENT,
        "editor.source.commands.implement_members",
    ),
    (
        generate::OVERRIDE,
        "editor.source.commands.override_methods",
    ),
    (go_to_test::GO_TO_TEST, "editor.source.commands.go_to_test"),
    (
        reformat_file::REFORMAT_FILE,
        "editor.source.commands.reformat_file",
    ),
    (
        prettier::REFORMAT,
        "editor.source.commands.reformat_with_prettier",
    ),
    (
        imports::TOGGLE_HINTS,
        "editor.source.commands.toggle_import_hints",
    ),
    (
        imports::REMOVE_UNUSED,
        "editor.source.commands.remove_unused_imports",
    ),
    (imports::SORT, "editor.source.commands.sort_imports"),
];

/// The settings that are on or off, with what they are without a word of the person.
const SWITCHES: [(&str, bool, &str); 12] = [
    (
        generate::SAYS_OVERRIDE,
        true,
        "editor.source.settings.says_override",
    ),
    (
        generate::CALLS_PARENT,
        true,
        "editor.source.settings.calls_parent",
    ),
    (
        aligning::ON_TYPING,
        true,
        "editor.source.settings.align_on_typing",
    ),
    (imports::HINTS, true, "editor.source.settings.import_hints"),
    (
        imports::ON_THE_FLY,
        false,
        "editor.source.settings.on_the_fly",
    ),
    (
        imports::carried::ON_PASTE,
        true,
        "editor.source.settings.imports_on_paste",
    ),
    (
        saving::OPTIMIZE_IMPORTS,
        false,
        "editor.source.settings.optimize_imports_on_save",
    ),
    (saving::FIX, false, "editor.source.settings.fix_on_save"),
    (
        saving::KEEP_AT_THE_CARET,
        true,
        "editor.source.settings.keep_at_the_caret",
    ),
    (
        saving::REMOVE_BLANK_LINES,
        false,
        "editor.source.settings.remove_blank_lines",
    ),
    (
        saving::FINAL_NEWLINE,
        false,
        "editor.source.settings.final_newline",
    ),
    (
        saving::EDITORCONFIG,
        true,
        "editor.source.settings.editorconfig",
    ),
];

/// The values of a setting with their titles; the first one is what it is without a word of the person.
type Choices = &'static [(&'static str, &'static str)];

/// The settings with a choice.
const CHOICES: [(&str, &str, Choices); 3] = [
    (
        aligning::ON_PASTE,
        "editor.source.settings.reformat_on_paste",
        &[
            (aligning::INDENT_BLOCK, "editor.source.choices.indent_block"),
            (
                aligning::INDENT_EACH_LINE,
                "editor.source.choices.indent_each_line",
            ),
            (
                aligning::REFORMAT_BLOCK,
                "editor.source.choices.reformat_block",
            ),
            (aligning::NONE, "editor.source.choices.none"),
        ],
    ),
    (
        saving::FORMAT_SCOPE,
        "editor.source.settings.format_scope",
        &[
            (saving::WHOLE_FILE, "editor.source.choices.whole_file"),
            (saving::CHANGED_LINES, "editor.source.choices.changed_lines"),
        ],
    ),
    (
        saving::STRIP,
        "editor.source.settings.strip",
        &[
            (
                saving::MODIFIED_LINES,
                "editor.source.choices.modified_lines",
            ),
            (saving::ALL_LINES, "editor.source.choices.all_lines"),
            (saving::NONE, "editor.source.choices.none"),
        ],
    ),
];

fn contributions() -> Vec<Contribution> {
    let commands = COMMANDS.map(|(id, title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: Some(key_contexts::EDITOR.into()),
            parameters: Vec::new(),
        }
        .into()
    });
    // The menu of the tree gives them its row; without one they are about the whole project.
    let of_files = [
        (bulk::REFORMAT, "editor.source.commands.reformat_files"),
        (
            prettier::REFORMAT_FILES,
            "editor.source.commands.reformat_files_with_prettier",
        ),
        (
            bulk::OPTIMIZE,
            "editor.source.commands.optimize_imports_in_files",
        ),
    ];
    let of_files = of_files.map(|(id, title)| {
        let parameter = |name: &str| Parameter {
            name: name.into(),
            kind: ValueKind::Text,
            required: false,
        };
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: None,
            parameters: vec![parameter(bulk::DIRECTORY), parameter(bulk::PATH)],
        }
        .into()
    });
    let setting = |key: &str, kind, default, description: &str, choices| {
        Contribution::from(Setting {
            key: key.into(),
            kind,
            default,
            description_key: description.into(),
            choices,
            program: false,
        })
    };
    let switches = SWITCHES.map(|(key, default, description)| {
        let default = Value::Boolean(default);
        setting(key, ValueKind::Boolean, default, description, Vec::new())
    });
    let choices = CHOICES.map(|(key, description, values)| {
        let text = |value: &str| Value::Text(value.to_owned());
        let choices = values.iter().map(|(value, title)| SettingChoice {
            value: text(value),
            title_key: (*title).to_owned(),
        });
        let choices = choices.collect();
        setting(
            key,
            ValueKind::Text,
            text(values[0].0),
            description,
            choices,
        )
    });
    let files = setting(
        saving::FORMAT_FILES,
        ValueKind::Texts,
        Value::Texts(Vec::new()),
        "editor.source.settings.format_files",
        Vec::new(),
    );
    let settings = switches.into_iter().chain(choices).chain([files]);
    let commands = commands.into_iter().chain(of_files);
    let commands = commands.chain([prepared::contribution()]);
    let commands = commands.chain(cleanup::contributions());
    commands.chain(settings).collect()
}

fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    _tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    if let Some(done) = cleanup::run_command(s, command, args) {
        return Some(done);
    }
    match command {
        prettier::REFORMAT => prettier::reformat(&mut s.editor),
        bulk::REFORMAT | bulk::OPTIMIZE | prettier::REFORMAT_FILES => {
            let text = |name: &str| {
                let argument = args.iter().find(|argument| argument.name == name)?;
                match &argument.value {
                    Value::Text(text) => Some(text.clone()),
                    _ => None,
                }
            };
            let (directory, path) = (text(bulk::DIRECTORY), text(bulk::PATH));
            bulk::open(
                &mut s.editor,
                s.project.as_ref(),
                bulk::What::of(command),
                directory,
                path,
            );
        }
        prepared::PREPARE => prepared::start(&mut s.editor, args),
        generate::GENERATE => generate::menu(&mut s.editor),
        generate::IMPLEMENT => generate::members(&mut s.editor, Which::ToImplement),
        generate::OVERRIDE => generate::members(&mut s.editor, Which::ToOverride),
        go_to_test::GO_TO_TEST => {
            go_to_test::go(&mut s.editor, s.project.as_ref());
        }
        reformat_file::REFORMAT_FILE => {
            reformat_file::open(&mut s.editor);
        }
        imports::TOGGLE_HINTS => settings::toggle(s, imports::HINTS),
        imports::REMOVE_UNUSED => {
            let tool = t!("editor.source.commands.remove_unused_imports").into_owned();
            tools::make_of_the_file(&mut s.editor, tool, "Remove Unused Imports");
        }
        imports::SORT => {
            let tool = t!("editor.source.commands.sort_imports").into_owned();
            tools::make_of_the_file(&mut s.editor, tool, "Sort Imports");
        }
        _ => return None,
    }
    Some(Ok(()))
}
