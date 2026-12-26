//! What the part gives the program: its commands, its settings and its items of the menu of the editor (docs/decisions/0180).

use webcyclone_core::{
    ELEMENT,
    api::{
        commands::{Command, Parameter},
        manifest::Contribution,
        menus::{Menu, MenuItem},
        settings::{Setting, SettingChoice},
        values::{Value, ValueKind},
    },
};

use super::{
    breadcrumbs, corner, definition, encoding, encodings, folding, folding::view as folds, hints,
    lines, margin, marks, sticky, usages, vision, whitespaces, wraps, zoom,
};
use crate::{
    color_schemes,
    editor::{
        changes_view,
        language::{
            documentation, hierarchy, parameters,
            tools::{related, source},
        },
    },
    fonts::LIGATURES_SETTING,
    key_contexts::EDITOR,
};

/// The commands that are not in a table of their module, and their titles.
const COMMANDS: &[(&str, &str)] = &[
    (
        vision::TOGGLE,
        "editor.code_view.commands.toggle_code_vision",
    ),
    (
        hints::TOGGLE,
        "editor.code_view.commands.toggle_inlay_hints",
    ),
    (
        hints::CONFIGURE,
        "editor.code_view.commands.configure_inlay_hints",
    ),
    (
        documentation::window::TOGGLE,
        "editor.code_view.commands.documentation",
    ),
    (hierarchy::CALLS, "editor.code_view.commands.call_hierarchy"),
    (hierarchy::TYPES, "editor.code_view.commands.type_hierarchy"),
    (
        hierarchy::METHOD,
        "editor.code_view.commands.method_hierarchy",
    ),
    (
        hierarchy::IMPORTS,
        "editor.code_view.commands.import_hierarchy",
    ),
    (hierarchy::TOGGLE, "editor.code_view.hierarchy.title"),
    (
        hierarchy::VIEW_OPTIONS,
        "editor.code_view.commands.hierarchy_view_options",
    ),
    (
        hierarchy::EXPAND_ALL,
        "editor.code_view.commands.hierarchy_expand_all",
    ),
    (
        hierarchy::REFRESH,
        "editor.code_view.commands.hierarchy_refresh",
    ),
    (
        hierarchy::JUMP,
        "editor.code_view.commands.hierarchy_jump_to_source",
    ),
    (
        hierarchy::BASE_ON_THIS,
        "editor.code_view.commands.hierarchy_base_on_this",
    ),
    (
        hierarchy::SHOW_IN_EDITOR,
        "editor.code_view.commands.hierarchy_show_in_editor",
    ),
    (
        definition::QUICK_DEFINITION,
        "editor.code_view.commands.quick_definition",
    ),
    (
        definition::QUICK_DEFINITION_OF_FILE,
        "editor.code_view.commands.quick_definition_of_file",
    ),
    (
        definition::QUICK_TYPE_DEFINITION,
        "editor.code_view.commands.quick_type_definition",
    ),
    (
        related::GO_TO_RELATED,
        "editor.code_view.commands.go_to_related",
    ),
    (
        source::GO_TO_SOURCE,
        "editor.code_view.commands.go_to_source",
    ),
    (
        marks::GO_TO_SUPER_METHOD,
        "editor.code_view.commands.go_to_super_method",
    ),
    (
        margin::TOGGLE_LINE_NUMBERS,
        "editor.code_view.commands.toggle_line_numbers",
    ),
    (
        margin::TOGGLE_INDENT_GUIDES,
        "editor.code_view.commands.toggle_indent_guides",
    ),
    (
        margin::CONFIGURE_ICONS,
        "editor.code_view.commands.configure_gutter_icons",
    ),
    (
        sticky::TOGGLE,
        "editor.code_view.commands.toggle_sticky_lines",
    ),
    (
        sticky::CONFIGURE,
        "editor.code_view.commands.configure_sticky_lines",
    ),
    (
        breadcrumbs::TOGGLE,
        "editor.code_view.commands.toggle_breadcrumbs",
    ),
    (
        breadcrumbs::CONFIGURE,
        "editor.code_view.commands.configure_breadcrumbs",
    ),
    (
        whitespaces::TOGGLE,
        "editor.code_view.commands.toggle_whitespaces",
    ),
    (wraps::TOGGLE, "editor.code_view.commands.toggle_soft_wrap"),
    (
        wraps::CONFIGURE,
        "editor.code_view.commands.configure_soft_wrap",
    ),
    (
        zoom::INCREASE,
        "editor.code_view.commands.increase_font_size",
    ),
    (
        zoom::DECREASE,
        "editor.code_view.commands.decrease_font_size",
    ),
    (zoom::RESET, "editor.code_view.commands.reset_font_size"),
];

/// The settings that are on or off, with what they are at first.
const SWITCHES: &[(&str, bool, &str)] = &[
    (
        folds::BOTTOM_ARROWS,
        false,
        "editor.code_view.settings.folding_bottom_arrows",
    ),
    (
        folds::HEADER,
        true,
        "editor.code_view.settings.fold_file_header",
    ),
    (
        folds::IMPORTS,
        true,
        "editor.code_view.settings.fold_imports",
    ),
    (
        folds::DOCUMENTATION,
        false,
        "editor.code_view.settings.fold_documentation",
    ),
    (
        folds::FUNCTIONS,
        false,
        "editor.code_view.settings.fold_method_bodies",
    ),
    (
        folds::CUSTOMS,
        false,
        "editor.code_view.settings.fold_custom_regions",
    ),
    (
        usages::OF_THE_NAME,
        true,
        "editor.code_view.settings.highlight_usages",
    ),
    (
        usages::OF_THE_SELECTION,
        true,
        "editor.code_view.settings.highlight_selected_text",
    ),
    (
        marks::MARKS,
        true,
        "editor.code_view.settings.inheritance_marks",
    ),
    (
        margin::IMPLEMENTED,
        true,
        "editor.code_view.settings.gutter_implemented",
    ),
    (
        margin::IMPLEMENTS,
        true,
        "editor.code_view.settings.gutter_implements",
    ),
    (
        margin::OVERRIDDEN,
        true,
        "editor.code_view.settings.gutter_overridden",
    ),
    (
        margin::OVERRIDES,
        true,
        "editor.code_view.settings.gutter_overrides",
    ),
    (
        vision::VISION,
        false,
        "editor.code_view.settings.code_vision",
    ),
    (
        vision::USAGES,
        true,
        "editor.code_view.settings.code_vision_usages",
    ),
    (
        vision::IMPLEMENTATIONS,
        true,
        "editor.code_view.settings.code_vision_implementations",
    ),
    (
        changes_view::HIGHLIGHTED,
        true,
        "editor.code_view.settings.highlight_changes",
    ),
    (
        changes_view::OF_SPACES,
        false,
        "editor.code_view.settings.highlight_whitespace_changes",
    ),
    (
        vision::AUTHOR,
        true,
        "editor.code_view.settings.code_vision_author",
    ),
    (
        hierarchy::BY_NAME,
        false,
        "editor.code_view.settings.hierarchy_by_name",
    ),
    (
        hierarchy::TO_SOURCE,
        false,
        "editor.code_view.settings.hierarchy_to_source",
    ),
    (
        hints::PARAMETERS,
        true,
        "editor.code_view.settings.inlay_hints_parameters",
    ),
    (
        hints::EVERY_PARAMETER,
        false,
        "editor.code_view.settings.inlay_hints_every_parameter",
    ),
    (
        hints::VALUES,
        false,
        "editor.code_view.settings.inlay_hints_values",
    ),
    (
        hints::TYPES,
        false,
        "editor.code_view.settings.inlay_hints_types",
    ),
    (
        margin::INDENT_GUIDES,
        true,
        "editor.code_view.settings.indent_guides",
    ),
    (
        sticky::STICKY_LINES,
        true,
        "editor.code_view.settings.sticky_lines",
    ),
    (
        whitespaces::WHITESPACES,
        false,
        "editor.code_view.settings.show_whitespaces",
    ),
    (
        whitespaces::LEADING,
        true,
        "editor.code_view.settings.whitespaces_leading",
    ),
    (
        whitespaces::INNER,
        true,
        "editor.code_view.settings.whitespaces_inner",
    ),
    (
        whitespaces::TRAILING,
        true,
        "editor.code_view.settings.whitespaces_trailing",
    ),
    (
        whitespaces::SELECTED,
        true,
        "editor.code_view.settings.whitespaces_selected",
    ),
    (
        lines::GUIDES,
        true,
        "editor.code_view.settings.show_visual_guides",
    ),
    (
        lines::SEPARATORS,
        false,
        "editor.code_view.settings.method_separators",
    ),
    (
        lines::SCOPE,
        false,
        "editor.code_view.settings.highlight_current_scope",
    ),
    (
        wraps::SOFT_WRAP,
        true,
        "editor.code_view.settings.soft_wrap",
    ),
    (
        wraps::INDENT,
        true,
        "editor.code_view.settings.soft_wrap_indent",
    ),
    (
        zoom::BY_THE_WHEEL,
        false,
        "editor.code_view.settings.wheel_changes_font_size",
    ),
    (
        LIGATURES_SETTING,
        false,
        "editor.code_view.settings.ligatures",
    ),
    (
        corner::COMPACT,
        false,
        "editor.code_view.settings.compact_problems_widget",
    ),
    (
        documentation::ON_MOUSE_MOVE,
        true,
        "editor.code_view.settings.documentation_on_mouse_move",
    ),
    (
        documentation::TOOLBAR,
        false,
        "editor.code_view.settings.documentation_toolbar",
    ),
    (
        parameters::FULL,
        false,
        "editor.code_view.settings.parameter_info_full",
    ),
    (
        parameters::WHILE_TYPING,
        true,
        "editor.code_view.settings.parameter_info_while_typing",
    ),
];

/// A choice of a setting and its title.
type Choice = (&'static str, &'static str);

/// The settings with choices; the first one is what they are at first.
const CHOICES: &[(&str, &str, &[Choice])] = &[
    (
        encodings::OTHERWISE,
        "editor.code_view.settings.other_encoding",
        &[
            ("", "editor.code_view.choices.ask_for_the_encoding"),
            ("windows-1251", "editor.code_view.choices.windows_1251"),
            ("windows-1252", "editor.code_view.choices.windows_1252"),
            ("windows-1250", "editor.code_view.choices.windows_1250"),
            ("KOI8-R", "editor.code_view.choices.koi8_r"),
            ("KOI8-U", "editor.code_view.choices.koi8_u"),
            ("IBM866", "editor.code_view.choices.ibm866"),
            ("ISO-8859-1", "editor.code_view.choices.iso_8859_1"),
            ("ISO-8859-2", "editor.code_view.choices.iso_8859_2"),
            ("ISO-8859-5", "editor.code_view.choices.iso_8859_5"),
            ("ISO-8859-15", "editor.code_view.choices.iso_8859_15"),
        ],
    ),
    (
        hierarchy::SCOPE,
        "editor.code_view.settings.hierarchy_scope",
        &[
            ("all", "editor.code_view.choices.hierarchy_all"),
            ("project", "editor.code_view.choices.hierarchy_project"),
            ("tests", "editor.code_view.choices.hierarchy_tests"),
            ("file", "editor.code_view.choices.hierarchy_file"),
            ("class", "editor.code_view.choices.hierarchy_class"),
        ],
    ),
    (
        documentation::FONT_SIZE,
        "editor.code_view.settings.documentation_font_size",
        &[
            (documentation::NORMAL, "editor.code_view.choices.normal"),
            (documentation::SMALL, "editor.code_view.choices.small"),
            (documentation::LARGE, "editor.code_view.choices.large"),
            (documentation::LARGEST, "editor.code_view.choices.largest"),
        ],
    ),
    (
        hints::HINTS,
        "editor.code_view.settings.inlay_hints",
        &[
            (hints::ALWAYS, "editor.code_view.choices.hints_always"),
            (hints::WHILE_HELD, "editor.code_view.choices.while_held"),
            (hints::NEVER, "editor.code_view.choices.never"),
        ],
    ),
    (
        folds::ARROWS,
        "editor.code_view.settings.folding_arrows",
        &[
            (folds::ON_HOVER, "editor.code_view.choices.on_hover"),
            (folds::ALWAYS, "editor.code_view.choices.always"),
        ],
    ),
    (
        corner::NEXT_PROBLEM,
        "editor.code_view.settings.next_problem",
        &[
            (corner::BY_POSITION, "editor.code_view.choices.all"),
            (corner::BY_SEVERITY, "editor.code_view.choices.most_severe"),
        ],
    ),
    (
        margin::LINE_NUMBERS,
        "editor.code_view.settings.line_numbers",
        &[
            (margin::ABSOLUTE, "editor.code_view.choices.absolute"),
            (margin::RELATIVE, "editor.code_view.choices.relative"),
            (margin::HYBRID, "editor.code_view.choices.hybrid"),
            (margin::HIDDEN, "editor.code_view.choices.hidden"),
        ],
    ),
    (
        breadcrumbs::BREADCRUMBS,
        "editor.code_view.settings.breadcrumbs",
        &[
            (breadcrumbs::BOTTOM, "editor.code_view.choices.bottom"),
            (breadcrumbs::TOP, "editor.code_view.choices.top"),
            (breadcrumbs::HIDDEN, "editor.code_view.choices.not_shown"),
        ],
    ),
];

/// The settings that are a number, with what they are at first.
const NUMBERS: &[(&str, i64, &str)] = &[
    (
        documentation::DELAY,
        documentation::DELAY_STANDARD,
        "editor.code_view.settings.documentation_delay",
    ),
    (
        parameters::DELAY,
        parameters::DELAY_STANDARD,
        "editor.code_view.settings.parameter_info_delay",
    ),
    (
        sticky::LIMIT,
        sticky::LIMIT_STANDARD,
        "editor.code_view.settings.sticky_lines_limit",
    ),
    (
        lines::HARD_WRAP,
        lines::HARD_WRAP_STANDARD,
        "editor.code_view.settings.hard_wrap_at",
    ),
    (
        wraps::LONGER_THAN,
        wraps::LONGER_THAN_STANDARD,
        "editor.code_view.settings.soft_wrap_longer_than",
    ),
];

/// The settings that are a list, with what is in it at first.
const LISTS: &[(&str, &[&str], &str)] = &[
    (
        encodings::OF_FILES,
        &[],
        "editor.code_view.settings.file_encodings",
    ),
    (
        wraps::MASKS,
        wraps::MASKS_STANDARD,
        "editor.code_view.settings.soft_wrap_files",
    ),
    (
        hints::EXCEPT,
        &[],
        "editor.code_view.settings.inlay_hints_except",
    ),
    (
        sticky::EXCEPT,
        &[],
        "editor.code_view.settings.sticky_lines_except",
    ),
    (
        breadcrumbs::EXCEPT,
        &[],
        "editor.code_view.settings.breadcrumbs_except",
    ),
    (
        lines::COLUMNS,
        &[],
        "editor.code_view.settings.visual_guides",
    ),
];

/// The settings that are a text, empty at first.
const TEXTS: &[(&str, &str)] = &[(
    color_schemes::SETTING,
    "editor.code_view.settings.color_scheme",
)];

/// The items of the menu of the editor: the command, the group and the place in it.
const ITEMS: &[(&str, i32, i32)] = &[
    // After Go to Type Declaration, as in the reference.
    (marks::GO_TO_SUPER_METHOD, 70, 40),
    // The submenu Folding, in the order of the reference.
    ("editor.unfold", 30, 50),
    ("editor.fold", 30, 51),
    ("editor.unfold-recursively", 30, 52),
    ("editor.fold-recursively", 30, 53),
    ("editor.unfold-all", 30, 54),
    ("editor.fold-all", 30, 55),
    ("editor.toggle-fold", 30, 56),
];

pub fn contributions() -> Vec<Contribution> {
    let folding = folding::COMMANDS.iter().map(|(id, title, _)| (*id, *title));
    let commands = folding.chain(usages::COMMANDS);
    let commands = commands.chain(COMMANDS.iter().copied());
    let commands = commands.chain(encoding::COMMANDS);
    let commands = commands.map(|(id, title)| {
        Command {
            id: id.into(),
            title_key: title.into(),
            condition: match id {
                // A tool window opens from anywhere.
                documentation::window::TOGGLE | hierarchy::TOGGLE => None,
                // The window runs it for a row of its own.
                hierarchy::SHOW_IN_EDITOR => None,
                id if hierarchy::IN_THE_WINDOW.contains(&id) => {
                    Some(hierarchy::CONDITION.to_owned())
                }
                // The status bar runs it wherever the focus is.
                encoding::CHOOSE => None,
                definition::QUICK_DEFINITION_OF_FILE => Some(definition::ON_A_FILE.to_owned()),
                hierarchy::IMPORTS => Some(format!("{EDITOR} || ({})", definition::ON_A_FILE)),
                _ => Some(EDITOR.to_owned()),
            },
            parameters: match id {
                id if id == definition::QUICK_DEFINITION_OF_FILE
                    || id == hierarchy::IMPORTS
                    || hierarchy::OF_A_ROW.contains(&id) =>
                {
                    vec![Parameter {
                        name: ELEMENT.into(),
                        kind: ValueKind::Text,
                        required: false,
                    }]
                }
                _ => Vec::new(),
            },
        }
        .into()
    });
    let setting = |key: &str, default: Value, description: &str, choices: &[Choice]| {
        let choices = choices.iter().map(|(choice, title)| SettingChoice {
            value: Value::Text((*choice).into()),
            title_key: (*title).into(),
        });
        let kind = match default {
            Value::Boolean(_) => ValueKind::Boolean,
            Value::Integer(_) => ValueKind::Integer,
            Value::Texts(_) => ValueKind::Texts,
            _ => ValueKind::Text,
        };
        Setting {
            key: key.into(),
            kind,
            default,
            description_key: description.into(),
            choices: choices.collect(),
            program: false,
        }
        .into()
    };
    let switches = SWITCHES.iter().map(|(key, default, description)| {
        setting(key, Value::Boolean(*default), description, &[])
    });
    let choices = CHOICES.iter().map(|(key, description, choices)| {
        let default = Value::Text(choices[0].0.into());
        setting(key, default, description, choices)
    });
    let numbers = NUMBERS.iter().map(|(key, default, description)| {
        setting(key, Value::Integer(*default), description, &[])
    });
    let lists = LISTS.iter().map(|(key, default, description)| {
        let default = default.iter().map(|item| (*item).to_owned());
        setting(key, Value::Texts(default.collect()), description, &[])
    });
    let texts = TEXTS
        .iter()
        .map(|(key, description)| setting(key, Value::Text(String::new()), description, &[]));
    let items = ITEMS.iter().map(|(command, group, order)| {
        MenuItem {
            command: (*command).into(),
            menu: Menu::Editor,
            group: *group,
            order: *order,
        }
        .into()
    });
    // After Find Usages and the searches of the window Project (crates/builtin/project_tree/src/menu.rs).
    let of_a_file = MenuItem {
        command: hierarchy::IMPORTS.into(),
        menu: Menu::ToolWindow(definition::PROJECT.into()),
        group: 30,
        order: 30,
    };
    commands
        .chain(switches)
        .chain(choices)
        .chain(numbers)
        .chain(lists)
        .chain(texts)
        .chain(items)
        .chain([of_a_file.into()])
        .collect()
}
