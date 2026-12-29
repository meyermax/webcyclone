//! Where the settings are in the window (U45, UI-116, UI-117, docs/decisions/0192): the tree of the pages as in the
//! reference, the group of a page a setting is in, and its short name. The declaration of a setting in the contract of the
//! plugins has a key and a description only, so the window knows the places of the settings of the program itself. A
//! setting it does not know, such as one of a plugin of the person, is on the page of its plugin under Other Settings, by
//! its description.

use std::borrow::Cow;

use rust_i18n::t;

/// A page of the window.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Page {
    /// One of [`TREE`], by its name.
    Own(&'static str),
    /// The settings of a plugin that have no place of their own, by the id of the plugin.
    Plugin(String),
}

impl Page {
    pub const KEYMAP: Self = Self::Own("keymap");
    /// The page that changes the color schemes (U44).
    pub const COLOR_SCHEME: Self = Self::Own("color-scheme");
    /// The page with the program git and what the plugin does with it (G56).
    pub const GIT: Self = Self::Own("git");
    /// The page with the names of the files of each type (L14).
    pub const FILE_TYPES: Self = Self::Own("file-types");
    pub const MENUS_AND_TOOLBARS: Self = Self::Own("menus-and-toolbars");
    /// The page about JSON, YAML and their schemas (L22).
    pub const DATA_FILES: Self = Self::Own("data-files");
    /// The page of what the person trusts (U51): it has no settings.
    pub const TRUSTED: Self = Self::Own("trusted-locations");
    /// The page that writes the settings into a file and takes them from one (U59): it has no settings.
    pub const BACKUP: Self = Self::Own("backup");
    /// The page the window opens with.
    pub const FIRST: Self = Self::Own("appearance");

    /// The page of the program with this name.
    pub fn named(name: &str) -> Option<Self> {
        let found = TREE.iter().find(|(page, _)| *page == name);
        found.map(|(page, _)| Self::Own(page))
    }

    /// The name of the page in the keys of its elements.
    pub fn id(&self) -> String {
        match self {
            Self::Own(name) => (*name).to_owned(),
            Self::Plugin(plugin) => format!("plugin-{plugin}"),
        }
    }

    /// The page it is inside of.
    pub fn parent(&self) -> Option<Self> {
        match self {
            Self::Own(name) => {
                let found = TREE.iter().find(|(page, _)| page == name);
                found.and_then(|(_, parent)| parent.map(Self::Own))
            }
            Self::Plugin(_) => Some(Self::Own(OTHER)),
        }
    }

    /// The pages it is inside of, from the outer one.
    pub fn parents(&self) -> Vec<Self> {
        let mut parents: Vec<Self> = std::iter::successors(self.parent(), Self::parent).collect();
        parents.reverse();
        parents
    }

    /// Its title; `None` for the page of a plugin, which has the name of the plugin.
    pub fn title(&self) -> Option<Cow<'static, str>> {
        match self {
            Self::Own(name) => title(name),
            Self::Plugin(_) => None,
        }
    }
}

/// The page over the ones of the plugins.
const OTHER: &str = "other";

/// The pages in their order, each with the one it is inside of. A page without settings, of its own or inside, is not
/// shown, but for the keymap, the trusted locations and the backup.
pub const TREE: &[(&str, Option<&str>)] = &[
    ("appearance-behavior", None),
    ("appearance", Some("appearance-behavior")),
    ("menus-and-toolbars", Some("appearance-behavior")),
    ("search-everywhere", Some("appearance-behavior")),
    ("system-settings", Some("appearance-behavior")),
    ("trusted-locations", Some("appearance-behavior")),
    ("backup", Some("appearance-behavior")),
    ("keymap", None),
    ("editor", None),
    ("general", Some("editor")),
    ("editor-appearance", Some("general")),
    ("auto-import", Some("general")),
    ("breadcrumbs", Some("general")),
    ("code-completion", Some("general")),
    ("code-folding", Some("general")),
    ("editor-tabs", Some("general")),
    ("gutter-icons", Some("general")),
    ("postfix-completion", Some("general")),
    ("smart-keys", Some("general")),
    ("sticky-lines", Some("general")),
    ("code-editing", Some("editor")),
    ("font", Some("editor")),
    ("color-scheme", Some("editor")),
    ("code-style", Some("editor")),
    ("code-style-typescript", Some("code-style")),
    ("file-encodings", Some("editor")),
    ("file-types", Some("editor")),
    ("inlay-hints", Some("editor")),
    ("natural-languages", Some("editor")),
    ("language-injections", Some("editor")),
    ("todo", Some("editor")),
    ("plugins", None),
    ("version-control", None),
    ("commit", Some("version-control")),
    ("confirmation", Some("version-control")),
    ("git", Some("version-control")),
    ("directories", None),
    ("build", None),
    ("debugger", Some("build")),
    ("languages", None),
    ("data-files", Some("languages")),
    ("markdown", Some("languages")),
    ("shell", Some("languages")),
    ("typescript", Some("languages")),
    ("eslint", Some("languages")),
    ("biome", Some("languages")),
    ("oxlint", Some("languages")),
    ("stylelint", Some("languages")),
    ("prettier", Some("languages")),
    ("tools", None),
    ("actions-on-save", Some("tools")),
    ("claude-code", Some("tools")),
    ("structure", Some("tools")),
    ("tasks", Some("tools")),
    ("terminal", Some("tools")),
    (OTHER, None),
];

/// The place of a page in the order of the tree.
pub fn order(page: &Page) -> usize {
    let own = |name: &str| TREE.iter().position(|(page, _)| *page == name);
    match page {
        Page::Own(name) => own(name).unwrap_or(TREE.len()),
        // After the page they are inside of, in the order they came.
        Page::Plugin(_) => TREE.len(),
    }
}

fn title(page: &str) -> Option<Cow<'static, str>> {
    Some(match page {
        "appearance-behavior" => t!("settings_pages.appearance_behavior"),
        "appearance" | "editor-appearance" => t!("settings_pages.appearance"),
        "menus-and-toolbars" => t!("menu.menus_and_toolbars"),
        "search-everywhere" => t!("settings_pages.search_everywhere"),
        "system-settings" => t!("settings_pages.system_settings"),
        "trusted-locations" => t!("settings_pages.trusted_locations"),
        "backup" => t!("settings_pages.backup"),
        "keymap" => t!("settings_window.keymap.title"),
        "editor" => t!("settings_pages.editor"),
        "general" => t!("settings_pages.general"),
        "auto-import" => t!("settings_pages.auto_import"),
        "breadcrumbs" => t!("settings_pages.breadcrumbs"),
        "code-completion" => t!("settings_pages.code_completion"),
        "code-folding" => t!("settings_pages.code_folding"),
        "editor-tabs" => t!("settings_pages.editor_tabs"),
        "gutter-icons" => t!("settings_pages.gutter_icons"),
        "postfix-completion" => t!("settings_pages.postfix_completion"),
        "smart-keys" => t!("settings_pages.smart_keys"),
        "sticky-lines" => t!("settings_pages.sticky_lines"),
        "code-editing" => t!("settings_pages.code_editing"),
        "font" => t!("settings_pages.font"),
        "color-scheme" => t!("settings_pages.color_scheme"),
        "code-style" => t!("settings_pages.code_style"),
        "code-style-typescript" | "typescript" => t!("settings_pages.typescript"),
        "file-encodings" => t!("file_encodings.title"),
        "file-types" => t!("settings_pages.file_types"),
        "inlay-hints" => t!("settings_pages.inlay_hints"),
        "natural-languages" => t!("settings_pages.natural_languages"),
        "language-injections" => t!("settings_pages.language_injections"),
        "todo" => t!("settings_pages.todo"),
        "plugins" => t!("settings_pages.plugins"),
        "version-control" => t!("settings_pages.version_control"),
        "commit" => t!("settings_pages.commit"),
        "confirmation" => t!("settings_pages.confirmation"),
        "git" => t!("settings_pages.git"),
        "directories" => t!("settings_pages.directories"),
        "build" => t!("settings_pages.build"),
        "debugger" => t!("settings_pages.debugger"),
        "languages" => t!("settings_pages.languages"),
        "data-files" => t!("settings_pages.data_files"),
        "eslint" => t!("settings_pages.eslint"),
        "biome" => t!("settings_pages.biome"),
        "oxlint" => t!("settings_pages.oxlint"),
        "stylelint" => t!("settings_pages.stylelint"),
        "prettier" => t!("settings_pages.prettier"),
        "markdown" => t!("settings_pages.markdown"),
        "shell" => t!("settings_pages.shell"),
        "tools" => t!("settings_pages.tools"),
        "actions-on-save" => t!("settings_pages.actions_on_save"),
        "claude-code" => t!("settings_pages.claude_code"),
        "structure" => t!("settings_pages.structure"),
        "tasks" => t!("settings_pages.tasks"),
        "terminal" => t!("settings_pages.terminal"),
        OTHER => t!("settings_pages.other"),
        _ => return None,
    })
}

/// A group of settings of a page: the name of its heading, empty for the ones before the first heading, and the keys.
type Group = (&'static str, &'static [&'static str]);

/// The settings of each page, in the order they are shown.
const PLACES: &[(&str, &[Group])] = &[
    (
        "debugger",
        &[
            (
                "",
                &[
                    "debugger.show-window-at-stop",
                    "debugger.hide-window-at-end",
                    "debugger.click-removes-breakpoint",
                    "debugger.skipped-files",
                ],
            ),
            (
                "values",
                &[
                    "debugger.show-values-inline",
                    "debugger.values-under-the-pointer",
                    "debugger.sort-values",
                ],
            ),
            (
                "exceptions",
                &[
                    "debugger.stop-on-errors",
                    "debugger.stop-on-errors-named",
                    "debugger.stop-on-errors-if",
                ],
            ),
        ],
    ),
    (
        "appearance",
        &[
            (
                "",
                &[
                    "ui.theme",
                    "ui.zoom",
                    "ui.font-family",
                    "ui.background-picture",
                    "ui.background-strength",
                    "ui.compact-mode",
                    "ui.project-gradient",
                ],
            ),
            (
                "tool-windows",
                &[
                    "ui.tool-window-names",
                    "ui.tool-window-bars",
                    "ui.widescreen-tool-windows",
                    "ui.side-by-side-left",
                    "ui.side-by-side-right",
                    "ui.size-of-each-tool-window",
                ],
            ),
            (
                "presentation",
                &["ui.presentation-zoom", "ui.presentation-assistant"],
            ),
            (
                "status-bar",
                &[
                    "ui.status-bar",
                    "ui.hidden-status-widgets",
                    "ui.status-widgets-order",
                    "ui.navigation-bar",
                ],
            ),
            (
                "notifications",
                &["ui.system-notifications", "ui.quiet-notifications"],
            ),
            // The trees of the tool windows, and the one of the project (U7).
            ("tree-views", &["editor.tree-guides", "editor.tree-compact"]),
            (
                "project-tree",
                &[
                    "project-tree.folders-first",
                    "project-tree.sort-by-type",
                    "project-tree.excluded-files",
                    "project-tree.open-files-on-click",
                    "project-tree.open-directories-on-click",
                    "project-tree.follow-editor",
                    "project-tree.file-nesting",
                    "project-tree.nesting-rules",
                ],
            ),
        ],
    ),
    ("keymap", &[("", &["ui.keymap", "ui.abbreviations"])]),
    (
        "menus-and-toolbars",
        &[
            ("title-bar", &["ui.toolbar", "ui.toolbar-items"]),
            ("menus", &["ui.added-menu-items", "ui.hidden-menu-items"]),
            ("quick-lists", &["ui.quick-lists"]),
        ],
    ),
    (
        "search-everywhere",
        &[(
            "",
            &[
                "ui.recent-files-first",
                "ui.text-in-search-everywhere",
                "ui.git-in-search-everywhere",
                "ui.search-everywhere-preview",
                "ui.double-tap-interval",
            ],
        )],
    ),
    (
        "system-settings",
        &[
            (
                "project",
                &[
                    "app.reopen-projects",
                    "app.open-projects-in",
                    "app.projects-directory",
                    "app.confirm-quit",
                    "app.stop-programs-at-close",
                ],
            ),
            (
                "autosave",
                &[
                    "editor.autosave",
                    "editor.autosave-on-switch",
                    "editor.autosave-after",
                ],
            ),
            ("region", &["ui.date-format"]),
            ("power", &["ui.power-save"]),
            ("agents", &["app.control-api"]),
        ],
    ),
    (
        "general",
        &[
            ("mouse", &["editor.wheel-changes-font-size"]),
            (
                "clipboard",
                &[
                    "editor.copy-line-without-selection",
                    "editor.select-copied-line",
                    "editor.paste-copied-line",
                    "editor.kept-copies",
                ],
            ),
            (
                "soft-wraps",
                &[
                    "editor.soft-wrap",
                    "editor.soft-wrap-files",
                    "editor.soft-wrap-longer-than",
                    "editor.soft-wrap-indent",
                ],
            ),
        ],
    ),
    (
        "editor-appearance",
        &[
            (
                "",
                &[
                    "editor.line-numbers",
                    "editor.method-separators",
                    "editor.indent-guides",
                    "editor.show-visual-guides",
                    "editor.code-lens",
                    "editor.colors-by-meaning",
                    "editor.color-of-each-variable",
                    "editor.intention-bulb",
                    "editor.intention-preview",
                ],
            ),
            (
                "whitespaces",
                &[
                    "editor.show-whitespaces",
                    "editor.whitespaces-leading",
                    "editor.whitespaces-inner",
                    "editor.whitespaces-trailing",
                    "editor.whitespaces-selected",
                ],
            ),
        ],
    ),
    (
        "auto-import",
        &[(
            "",
            &[
                "editor.import-hints",
                "editor.unambiguous-imports-on-the-fly",
                "editor.imports-on-paste",
            ],
        )],
    ),
    (
        "breadcrumbs",
        &[("", &["editor.breadcrumbs", "editor.breadcrumbs-except"])],
    ),
    (
        "code-completion",
        &[
            (
                "",
                &[
                    "editor.complete-while-typing",
                    "editor.completion-sort-by-name",
                    "editor.complete-by-characters",
                    "editor.completion-documentation",
                    "editor.completion-method-bodies",
                ],
            ),
            (
                "parameter-info",
                &[
                    "editor.parameter-info-while-typing",
                    "editor.parameter-info-delay",
                    "editor.parameter-info-full",
                ],
            ),
        ],
    ),
    (
        "code-folding",
        &[
            (
                "",
                &["editor.folding-arrows", "editor.folding-bottom-arrows"],
            ),
            (
                "fold-by-default",
                &[
                    "editor.fold-file-header",
                    "editor.fold-imports",
                    "editor.fold-documentation",
                    "editor.fold-method-bodies",
                    "editor.fold-custom-regions",
                ],
            ),
        ],
    ),
    (
        "editor-tabs",
        &[
            (
                "tabs-appearance",
                &[
                    "editor.tabs-placement",
                    "editor.tabs-layout",
                    "editor.tabs-pinned-row",
                    "editor.tabs-icons",
                    "editor.tabs-extensions",
                    "editor.tabs-mark-modified",
                    "editor.tabs-close-button",
                ],
            ),
            (
                "tabs-order",
                &[
                    "editor.tabs-sort-alphabetically",
                    "editor.tabs-open-at-the-end",
                ],
            ),
            (
                "tabs-opening",
                &[
                    "editor.tabs-preview",
                    "editor.splits-go-to-open-tab",
                    "editor.splits-even",
                    "editor.tabs-double-click-hides-tool-windows",
                ],
            ),
            (
                "tabs-closing",
                &["editor.tabs-limit", "editor.tabs-after-closing"],
            ),
        ],
    ),
    (
        "gutter-icons",
        &[(
            "",
            &[
                "editor.inheritance-marks",
                "editor.gutter-implemented",
                "editor.gutter-implements",
                "editor.gutter-overridden",
                "editor.gutter-overrides",
            ],
        )],
    ),
    (
        "postfix-completion",
        &[("", &["editor.postfix-completion", "editor.postfix-key"])],
    ),
    (
        "smart-keys",
        &[
            (
                "",
                &[
                    "editor.pair-brackets",
                    "editor.pair-quotes",
                    "editor.surround-selection",
                    "editor.tab-leaves-brackets",
                    "editor.camel-humps",
                    "editor.align-on-typing",
                    "editor.reformat-on-paste",
                ],
            ),
            (
                "comments",
                &[
                    "editor.comment-continues",
                    "editor.comment-moves-caret",
                    "editor.paste-continues-comment",
                ],
            ),
            (
                "javascript",
                &[
                    "editor.string-becomes-template",
                    "editor.dollar-surrounds-selection",
                    "editor.paste-escapes-in-strings",
                    "editor.paste-html-as-jsx",
                ],
            ),
            (
                "tags",
                &[
                    "editor.close-tags",
                    "editor.quote-attributes",
                    "editor.rename-paired-tags",
                ],
            ),
        ],
    ),
    (
        "sticky-lines",
        &[(
            "",
            &[
                "editor.sticky-lines",
                "editor.sticky-lines-limit",
                "editor.sticky-lines-except",
            ],
        )],
    ),
    (
        "code-editing",
        &[
            (
                "caret",
                &[
                    "editor.highlight-current-scope",
                    "editor.highlight-usages",
                    "editor.highlight-selected-text",
                ],
            ),
            (
                "quick-documentation",
                &[
                    "editor.documentation-on-mouse-move",
                    "editor.documentation-delay",
                    "editor.documentation-toolbar",
                    "editor.documentation-font-size",
                    "editor.package-versions",
                ],
            ),
            (
                "problems",
                &["editor.next-problem", "editor.compact-problems-widget"],
            ),
        ],
    ),
    (
        "font",
        &[(
            "",
            &[
                "editor.font-family",
                "editor.font-size",
                "editor.line-spacing",
                "editor.ligatures",
            ],
        )],
    ),
    ("color-scheme", &[("", &["editor.color-scheme"])]),
    (
        "code-style",
        &[
            (
                "indents",
                &[
                    "editor.indent-size",
                    "editor.indent-with-tabs",
                    "editor.detect-indents",
                    "editor.editorconfig",
                ],
            ),
            (
                "long-lines",
                &["editor.hard-wrap-at", "editor.visual-guides"],
            ),
        ],
    ),
    (
        "code-style-typescript",
        &[
            ("punctuation", &["lsp.quotes", "lsp.semicolons"]),
            (
                "imports",
                &[
                    "lsp.import-paths",
                    "lsp.import-endings",
                    "lsp.import-types",
                    "lsp.import-not-from",
                    "lsp.import-order",
                    "lsp.import-type-order",
                ],
            ),
            (
                "generation",
                &[
                    "editor.generate-override-keyword",
                    "editor.override-calls-parent",
                ],
            ),
        ],
    ),
    (
        "file-encodings",
        &[("", &["editor.file-encodings", "editor.other-encoding"])],
    ),
    (
        "file-types",
        &[(
            "",
            &[
                "editor.file-types",
                "project-tree.ignored",
                "editor.files-of-plugins",
                "editor.typescript-answers",
            ],
        )],
    ),
    (
        "inlay-hints",
        &[
            (
                "",
                &[
                    "editor.inlay-hints",
                    "editor.inlay-hints-types",
                    "editor.inlay-hints-values",
                    "editor.inlay-hints-parameters",
                    "editor.inlay-hints-every-parameter",
                    "editor.inlay-hints-except",
                ],
            ),
            (
                "code-vision",
                &[
                    "editor.code-vision",
                    "editor.code-vision-usages",
                    "editor.code-vision-implementations",
                    "editor.code-vision-author",
                ],
            ),
        ],
    ),
    (
        "natural-languages",
        &[
            (
                "",
                &[
                    "editor.spelling",
                    "editor.spelling-words",
                    "editor.spelling-project-words",
                    "editor.spelling-dictionaries",
                ],
            ),
            ("grammar", &["editor.grammar"]),
        ],
    ),
    (
        "language-injections",
        &[("", &["editor.language-injections"])],
    ),
    (
        "todo",
        &[(
            "",
            &["todo.patterns", "todo.continued-lines", "todo.filters"],
        )],
    ),
    ("plugins", &[("", &["plugins.port-threshold"])]),
    (
        "commit",
        &[
            ("", &["git.changes-open"]),
            (
                "commit-message",
                &[
                    "git.subject-limit",
                    "git.body-limit",
                    "git.task-pattern",
                    "git.task-prefix",
                    "git.commit-message-request",
                ],
            ),
            (
                "commit-checks",
                &[
                    "git.warn-crlf",
                    "git.warn-no-branch",
                    "git.warn-names",
                    "git.warn-large-files",
                ],
            ),
        ],
    ),
    (
        "tasks",
        &[(
            "",
            &["git.task-query", "git.task-branch", "git.task-message"],
        )],
    ),
    (
        "confirmation",
        &[(
            "",
            &[
                "git.new-files",
                "git.new-files-from-outside",
                "git.deleted-files",
            ],
        )],
    ),
    (
        "git",
        &[
            (
                "",
                &[
                    "git.path",
                    "git.repositories-inside",
                    "git.cherry-pick-suffix",
                    "git.cherry-pick-empty",
                    "git.issue-links",
                    "git.log-branch-click",
                    "app.tabs-of-branches",
                    "git.worktree-setup",
                ],
            ),
            (
                "git-push",
                &[
                    "git.push-window-after-commit",
                    "git.push-window-only-for-protected",
                    "git.protected-branches",
                    "git.push-rejected-update",
                    "git.push-tags",
                ],
            ),
            (
                "git-update",
                &["git.update-method", "git.fetch-every", "git.fetch-tags"],
            ),
            (
                "changed-lines",
                &[
                    "editor.highlight-changes",
                    "editor.highlight-whitespace-changes",
                ],
            ),
            (
                "inline-blame",
                &[
                    "editor.inline-blame",
                    "editor.blame-revision",
                    "editor.blame-date",
                    "editor.blame-author",
                    "editor.blame-colors",
                    "git.blame-ignore-whitespace",
                    "git.blame-movements",
                    "git.blame-commit-date",
                ],
            ),
            (
                "differences",
                &[
                    "git.diff-ignore",
                    "git.diff-highlighting",
                    "git.diff-context-lines",
                    "git.diff-soft-wraps",
                    "git.diff-whitespace",
                    "git.diff-line-numbers",
                    "git.diff-next-file-after-last",
                ],
            ),
            (
                "merges",
                &["git.merge-takes-changes", "git.merge-resolves-imports"],
            ),
        ],
    ),
    (
        "directories",
        &[(
            "",
            &[
                "search.excluded",
                "editor.test-directories",
                "editor.resource-directories",
            ],
        )],
    ),
    (
        "shell",
        &[(
            "",
            &["shell.check", "shell.shellcheck-path", "shell.shfmt-path"],
        )],
    ),
    (
        "data-files",
        &[(
            "",
            &[
                "data-files.schemas-from-the-network",
                "data-files.schemas",
                "data-files.smart-typing",
                "data-files.expand-pasted-keys",
            ],
        )],
    ),
    (
        "markdown",
        &[(
            "",
            &[
                "editor.markdown-layout",
                "editor.markdown-below",
                "editor.markdown-scroll-together",
                "editor.markdown-size",
                "editor.markdown-lists",
                "editor.markdown-tables",
                "editor.markdown-toolbar",
            ],
        )],
    ),
    (
        "typescript",
        &[(
            "",
            &[
                "lsp.typescript-server",
                "lsp.node",
                "lsp.typescript-server-python",
            ],
        )],
    ),
    (
        "eslint",
        &[(
            "",
            &[
                "lsp.eslint",
                "lsp.eslint-package",
                "lsp.eslint-config",
                "lsp.eslint-files",
                "lsp.eslint-severity",
                "lsp.old-linters",
            ],
        )],
    ),
    ("biome", &[("", &["biome.run"])]),
    ("oxlint", &[("", &["oxlint.run"])]),
    (
        "stylelint",
        &[(
            "",
            &[
                "lsp.stylelint",
                "lsp.stylelint-package",
                "lsp.stylelint-config",
                "lsp.stylelint-files",
            ],
        )],
    ),
    (
        "prettier",
        &[(
            "",
            &["lsp.prettier", "lsp.prettier-package", "lsp.prettier-files"],
        )],
    ),
    (
        "actions-on-save",
        &[
            (
                "reformat",
                &[
                    "editor.format-on-save",
                    "editor.format-on-save-scope",
                    "editor.format-on-save-files",
                    "editor.optimize-imports-on-save",
                    "editor.fix-on-save",
                ],
            ),
            (
                "clean",
                &[
                    "editor.strip-trailing-spaces",
                    "editor.remove-trailing-blank-lines",
                    "editor.keep-spaces-at-caret",
                    "editor.final-newline",
                ],
            ),
        ],
    ),
    (
        "claude-code",
        &[("", &["agent.claude-path", "agent.claude-arguments"])],
    ),
    (
        "structure",
        &[
            (
                "structure-window",
                &[
                    "navigation.structure-sort-by-visibility",
                    "navigation.structure-sort-alphabetically",
                    "navigation.structure-fields",
                    "navigation.structure-inherited",
                    "navigation.structure-group-inherited",
                    "navigation.structure-autoscroll-to-source",
                    "navigation.structure-autoscroll-from-source",
                ],
            ),
            (
                "file-structure",
                &[
                    "navigation.file-structure-sort-alphabetically",
                    "navigation.file-structure-inherited",
                    "navigation.file-structure-narrow-down",
                ],
            ),
            (
                "hierarchy-window",
                &[
                    "editor.hierarchy-scope",
                    "editor.hierarchy-sort-alphabetically",
                    "editor.hierarchy-autoscroll-to-source",
                ],
            ),
        ],
    ),
    (
        "terminal",
        &[
            (
                "",
                &[
                    "terminal.shell-path",
                    "terminal.shell-arguments",
                    "terminal.option-as-meta",
                    "terminal.programs-write-the-clipboard",
                ],
            ),
            ("font", &["terminal.font-family", "terminal.font-size"]),
        ],
    ),
];

fn heading(group: &str) -> Option<Cow<'static, str>> {
    Some(match group {
        "project" => t!("settings_groups.project"),
        "autosave" => t!("settings_groups.autosave"),
        "agents" => t!("settings_groups.agents"),
        "status-bar" => t!("settings_groups.status_bar"),
        "presentation" => t!("settings_groups.presentation"),
        "notifications" => t!("settings_groups.notifications"),
        "tool-windows" => t!("settings_groups.tool_windows"),
        "tree-views" => t!("settings_groups.tree_views"),
        "project-tree" => t!("settings_groups.project_tree"),
        "mouse" => t!("settings_groups.mouse"),
        "values" => t!("settings_groups.values"),
        "exceptions" => t!("settings_groups.exceptions"),
        "clipboard" => t!("settings_groups.clipboard"),
        "soft-wraps" => t!("settings_groups.soft_wraps"),
        "whitespaces" => t!("settings_groups.whitespaces"),
        "parameter-info" => t!("settings_groups.parameter_info"),
        "fold-by-default" => t!("settings_groups.fold_by_default"),
        "tabs-appearance" => t!("settings_groups.tabs_appearance"),
        "tabs-order" => t!("settings_groups.tabs_order"),
        "tabs-opening" => t!("settings_groups.tabs_opening"),
        "tabs-closing" => t!("settings_groups.tabs_closing"),
        "comments" => t!("settings_groups.comments"),
        "javascript" => t!("settings_groups.javascript"),
        "tags" => t!("settings_groups.tags"),
        "caret" => t!("settings_groups.caret"),
        "quick-documentation" => t!("settings_groups.quick_documentation"),
        "problems" => t!("settings_groups.problems"),
        "indents" => t!("settings_groups.indents"),
        "punctuation" => t!("settings_groups.punctuation"),
        "long-lines" => t!("settings_groups.long_lines"),
        "imports" => t!("settings_groups.imports"),
        "generation" => t!("settings_groups.generation"),
        "code-vision" => t!("settings_groups.code_vision"),
        "grammar" => t!("settings_groups.grammar"),
        "inline-blame" => t!("settings_groups.inline_blame"),
        "changed-lines" => t!("settings_groups.changed_lines"),
        "differences" => t!("settings_groups.differences"),
        "merges" => t!("settings_groups.merges"),
        "reformat" => t!("settings_groups.reformat"),
        "clean" => t!("settings_groups.clean"),
        "structure-window" => t!("settings_groups.structure_window"),
        "file-structure" => t!("settings_groups.file_structure"),
        "commit-message" => t!("settings_groups.commit_message"),
        "commit-checks" => t!("settings_groups.commit_checks"),
        "git-push" => t!("settings_groups.git_push"),
        "git-update" => t!("settings_groups.git_update"),
        "hierarchy-window" => t!("settings_groups.hierarchy_window"),
        "title-bar" => t!("settings_groups.title_bar"),
        "region" => t!("settings_groups.region"),
        "power" => t!("settings_groups.power"),
        "menus" => t!("settings_groups.menus"),
        "quick-lists" => t!("menu.quick_lists"),
        "font" => t!("settings_pages.font"),
        _ => return None,
    })
}

/// The settings that count in the file of the person only: a file of a project says nothing about them.
const ONLY_YOURS: &[&str] = &[
    "app.reopen-projects",
    "app.open-projects-in",
    "app.projects-directory",
    "app.control-api",
    "data-files.schemas-from-the-network",
    "editor.files-of-plugins",
    "editor.typescript-answers",
    "ui.quiet-notifications",
];

/// The settings that are no row of their page: a switch for each plugin on Editor | File Types, a list over the status bar.
const OF_THE_PAGE: &[&str] = &["editor.files-of-plugins", "editor.typescript-answers"];

pub fn is_of_the_page(key: &str) -> bool {
    OF_THE_PAGE.contains(&key)
}

pub fn is_only_yours(key: &str) -> bool {
    ONLY_YOURS.contains(&key)
}

/// Where a setting of the program is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub page: Page,
    /// The heading over it.
    pub group: Option<String>,
    /// Its number among all the settings that have a place.
    pub order: usize,
}

pub fn place_of(key: &str) -> Option<Place> {
    let mut order = 0;
    for (page, groups) in PLACES {
        for (group, keys) in *groups {
            if let Some(at) = keys.iter().position(|known| *known == key) {
                return Some(Place {
                    page: Page::Own(page),
                    group: heading(group).map(Cow::into_owned),
                    order: order + at,
                });
            }
            order += keys.len();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;
    use crate::settings_window::names;

    /// U45, UI-116, UI-117: every page has a title and is inside of a page before it; every setting has one place, on a page
    /// of the tree, under a heading that has a text, and a short name.
    #[test]
    fn u45_ui116_every_setting_of_the_program_has_its_place_and_its_name() {
        let mut before = HashSet::new();
        for (page, parent) in TREE {
            assert!(title(page).is_some(), "{page}");
            assert!(
                parent.is_none_or(|parent| before.contains(parent)),
                "{page}"
            );
            assert!(before.insert(*page), "{page} is there twice");
        }
        let mut places = HashSet::new();
        for (page, groups) in PLACES {
            assert!(before.contains(page), "{page}");
            for (group, keys) in *groups {
                assert_eq!(heading(group).is_none(), group.is_empty(), "{group}");
                for key in *keys {
                    assert!(names::name_of(key).is_some(), "{key}");
                    assert!(places.insert(*key), "{key} is there twice");
                }
            }
        }
        assert!(places.len() > 100, "{}", places.len());
    }

    /// U45: the settings stay in the order of the page, the ones of the first group first.
    #[test]
    fn u45_ui116_the_place_of_a_setting() {
        let of = |key: &str| place_of(key).unwrap();
        let (arrows, imports) = (of("editor.folding-arrows"), of("editor.fold-imports"));
        assert_eq!(arrows.page, Page::Own("code-folding"));
        assert_eq!(arrows.group, None);
        assert_eq!(imports.group.as_deref(), Some("Fold by default"));
        assert!(arrows.order < imports.order);
        assert!(of("ui.theme").order < arrows.order);
        assert_eq!(place_of("acme.wrap"), None);
        // L31: what looks for typos is together.
        let (typos, style) = (of("editor.spelling"), of("editor.grammar"));
        assert_eq!(typos.page, Page::Own("natural-languages"));
        assert_eq!((typos.page, typos.group), (style.page, None));
        assert_eq!(style.group.as_deref(), Some("Grammar and Style"));
        let parents = arrows.page.parents();
        assert_eq!(parents, [Page::Own("editor"), Page::Own("general")]);
        let acme = Page::Plugin("acme".into());
        assert_eq!(acme.parents(), [Page::Own(OTHER)]);
        assert_eq!(acme.id(), "plugin-acme");
    }
}
