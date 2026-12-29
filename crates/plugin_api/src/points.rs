//! Generated from `crates/plugin_api/wit` (AR-2) by `crates/plugin_api/bindgen/tests/bindings/points.rs`. Do not
//! edit: change the WIT files and run `sh scripts/update-plugin-api.sh`.
//!
//! The extension points that a third-party plugin uses (AG-2, AG-7): the data of the methods `contract.list` and
//! `contract.get` of the control API and of the pages `docs/agent/points`. The permission a function needs is data
//! of the core (`core::PERMISSION_RULES`), not of this file.

/// How a plugin uses an extension point.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// An array of tables of `plugin.toml` that declares something: `[[command]]`.
    Contribution,
    /// An interface the plugin implements and the core calls: a key of the default export of its code.
    Handler,
    /// An interface the plugin calls: an object of the module `webcyclone:plugin`.
    Service,
}

/// An extension point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// `command`, `command-handler`, `commands`.
    pub name: &'static str,
    pub kind: Kind,
    /// The first sentence of `text`.
    pub summary: &'static str,
    /// The documentation of the point: paragraphs apart by an empty line, an item of a list on a line of its own.
    pub text: &'static str,
    /// What the code of a plugin names: the key of a handler in the default export (`commandHandler`), the object
    /// of a service in `webcyclone:plugin` (`toolWindows`); empty for a contribution.
    pub script: &'static str,
    /// For a contribution: its array of tables in `plugin.toml`.
    pub table: Option<Table>,
    /// For a handler or a service: the functions a third-party plugin has, in the order of the WIT file.
    pub functions: &'static [Function],
    /// The TypeScript declarations of the types that the functions take and give, by their names.
    pub types: &'static [Declaration],
}

/// An array of tables of `plugin.toml`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Table {
    /// `command` is `[[command]]`.
    pub name: &'static str,
    /// The JSON Schema (2020-12) of one entry, with the keys as `plugin.toml` writes them.
    pub schema: &'static str,
}

/// A function of a handler or of a service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Function {
    /// `interface.function` as the WIT files and the permissions of the core name it: `tool-windows.refresh`.
    pub qualified: &'static str,
    /// As the code of a plugin names it: `refresh`.
    pub script: &'static str,
    pub text: &'static str,
    /// Its declaration in `webcyclone.d.ts` of the SDK.
    pub declaration: &'static str,
    /// Whether it is `async`: a service then gives a promise.
    pub is_async: bool,
    /// Whether it throws `ApiError`: a service that may fail.
    pub throws: bool,
}

/// A type of the SDK.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Declaration {
    pub name: &'static str,
    pub declaration: &'static str,
}

/// How the names and the values of the contract are in TypeScript.
pub const NAMES: &str = "Only what a third-party plugin may use is declared. Names: types in upper camel case, functions and fields in lower camel case, cases of enums and tags of variants as the contract writes them. A variant is `{ tag, val }`; `s64` is a number, and a value beyond 2^53 is refused; a service that may fail throws `ApiError`.";

/// The class of the errors that a service throws and a handler may throw.
pub const API_ERROR: &str = "/**\n * An error that a person or an agent can act on. A service throws it; a handler throws it to end\n * with an error. Anything else a handler throws ends it with the error `plugin.exception` and the place\n * in the source.\n */\nexport class ApiError extends Error {\n  constructor(error: { code: string; message: string; place?: string; expected?: string; fix?: string; source?: SourcePlace });\n  /**\n   * Stable identifier of the kind of error, `<area>.<reason>`: `commands.unknown`. Every code of WebCyclone,\n   * with what to do about it, is on the page `errors.md` of the documentation for agents (`docs.get`).\n   */\n  readonly code: string;\n  /** Where it happened: `plugin themes, command themes.toggle`. */\n  readonly place: string;\n  /** What was expected instead. */\n  readonly expected: string;\n  /** How to fix it. */\n  readonly fix: string;\n  /**\n   * Where in the files of a third-party plugin, so that the IDE opens it and lists it among the problems:\n   * the line of `plugin.toml` with the mistake, the place in TypeScript that does not parse, the frame of\n   * the plugin's code that threw. Absent for anything else, such as every error of a built-in plugin.\n   */\n  readonly source?: SourcePlace;\n}";

/// The points, the contributions first, then the handlers and the services, each in the order of the contract.
pub const POINTS: [Point; 46] = [
    Point {
        name: "command",
        kind: Kind::Contribution,
        summary: "Extension point \"commands\": actions with a stable id that Find Action, shortcuts and other plugins run.",
        text: "Extension point \"commands\": actions with a stable id that Find Action, shortcuts and other plugins run.",
        script: "",
        table: Some(Table {
            name: "command",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"title-key\": {\n      \"description\": \"Key of the title in the string resources.\",\n      \"type\": \"string\"\n    },\n    \"condition\": {\n      \"description\": \"When the command is available; absent means always. See `keymap.key-binding.context` for the syntax. Where it is not, Find Action shows it as inactive and its keys are free for the next binding.\",\n      \"type\": \"string\"\n    },\n    \"parameters\": {\n      \"description\": \"A command with required parameters is run by other code only: Find Action and shortcuts have nothing to pass.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"object\",\n        \"properties\": {\n          \"name\": {\n            \"description\": \"Not blank, unique in the command.\",\n            \"type\": \"string\"\n          },\n          \"kind\": {\n            \"description\": \"The type of a setting or of a command argument.\",\n            \"type\": \"string\",\n            \"enum\": [\n              \"boolean\",\n              \"integer\",\n              \"number\",\n              \"text\",\n              \"texts\"\n            ]\n          },\n          \"required\": {\n            \"type\": \"boolean\"\n          }\n        },\n        \"required\": [\n          \"name\",\n          \"kind\"\n        ],\n        \"additionalProperties\": false\n      }\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"title-key\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "key-binding",
        kind: Kind::Contribution,
        summary: "Extension point \"key bindings\": shortcuts of commands.",
        text: "Extension point \"key bindings\": shortcuts of commands.",
        script: "",
        table: Some(Table {
            name: "key-binding",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"command\": {\n      \"description\": \"Id of the command. A third-party plugin names its own commands or `editor.open-file` (`contribution.foreign-command`); a built-in plugin any. A command that does not exist is not an error: the plugin that owns it may be absent.\\n\\nThe keys of a third-party plugin are checked on the platform the application runs on: keys of the core or of a built-in plugin where both may work, their start, keys that type or edit text (a character, `space`, `enter`, `tab`, `backspace`, `delete`, Option with a character on macOS) unless the context is a window of the plugin (`tool-window == <its id>`), and the bindings past 200 are not registered (`keymap.taken`, `keymap.too-many`): the plugin is, with the problem at the line of the binding.\",\n      \"type\": \"string\"\n    },\n    \"keys\": {\n      \"description\": \"One or more keystrokes separated with spaces. A keystroke is modifiers and a key joined with dashes, all lowercase: `cmd-shift-a`, `ctrl-k ctrl-s`, `f5`. Modifiers: `ctrl`, `alt`, `shift`, `fn` and `cmd` (Command on macOS, Win on Windows, Super on Linux). A key is a single character, `f1` to `f35` or one of `backspace`, `back`, `delete`, `down`, `end`, `enter`, `escape`, `forward`, `home`, `insert`, `left`, `menu`, `pagedown`, `pageup`, `right`, `space`, `tab`, `up`.\\n\\nA modifier pressed and released twice in a row is written twice: `shift shift`. It is not a part of a chord.\",\n      \"type\": \"string\"\n    },\n    \"platforms\": {\n      \"description\": \"Where the binding works; empty means everywhere.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\",\n        \"enum\": [\n          \"macos\",\n          \"windows\",\n          \"linux\"\n        ]\n      }\n    },\n    \"context\": {\n      \"description\": \"When the binding works; absent means always. An expression over context keys the core sets: a key, `key == value`, `key != value`, `!`, `&&`, `||` and parentheses. Keys and values are ASCII letters, digits, `-`, `_` and `.`. `key != value` holds without the key too.\\n\\nThe keys say what is focused. These are the ones a plugin may rely on:\\n\\n- `main-window`: the main window, whatever is focused in it, but not a palette over it;\\n- `editor`: an editor tab;\\n- `editor-language`: the language of the document in the editor tab, see `documents`: `editor-language == typescript`;\\n- `tool-window`: a tool window, the value is its id: `tool-window == project-tree.project`;\\n- `tool-window-content`: what is in the tool window: `tree`, `list`, `text`, `native`, `table` or `form`;\\n- `view`: a tab of a native view, the value is the id of the `editor-view`: `view == git.diff`.\\n\\nA tool window that a built-in plugin draws may name one more, which holds while it has the focus (`tool-windows.native-content.key-context`): the terminal names `terminal`.\\n\\nA binding without a condition, or with one that holds in a palette too, such as `!editor`, takes its keys from the palette: Enter, Escape, the arrows, letters. Add `main-window` to leave them to it: `main-window && !editor`.\",\n      \"type\": \"string\"\n    }\n  },\n  \"required\": [\n    \"command\",\n    \"keys\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "setting",
        kind: Kind::Contribution,
        summary: "Extension point \"settings\": the schema of what a plugin lets its user configure.",
        text: "Extension point \"settings\": the schema of what a plugin lets its user configure.",
        script: "",
        table: Some(Table {
            name: "setting",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"key\": {\n      \"description\": \"Also the place in the settings file: `themes.current` is `current` in the table `[themes]`.\",\n      \"type\": \"string\"\n    },\n    \"kind\": {\n      \"description\": \"The type of a setting or of a command argument.\",\n      \"type\": \"string\",\n      \"enum\": [\n        \"boolean\",\n        \"integer\",\n        \"number\",\n        \"text\",\n        \"texts\"\n      ]\n    },\n    \"default\": {\n      \"description\": \"Has the kind `kind`.\\n\\nThe value of a setting or of a command argument.\",\n      \"type\": [\n        \"string\",\n        \"integer\",\n        \"number\",\n        \"boolean\",\n        \"array\"\n      ],\n      \"items\": {\n        \"type\": \"string\"\n      }\n    },\n    \"description-key\": {\n      \"description\": \"Key of the description in the string resources.\",\n      \"type\": \"string\"\n    },\n    \"choices\": {\n      \"description\": \"The values it may have, `default` among them; empty means any. A value in a settings file that is not one of them is not used.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"object\",\n        \"properties\": {\n          \"value\": {\n            \"description\": \"Has the kind of the setting.\\n\\nThe value of a setting or of a command argument.\",\n            \"type\": [\n              \"string\",\n              \"integer\",\n              \"number\",\n              \"boolean\",\n              \"array\"\n            ],\n            \"items\": {\n              \"type\": \"string\"\n            }\n          },\n          \"title-key\": {\n            \"description\": \"Key of its name in the string resources.\",\n            \"type\": \"string\"\n          }\n        },\n        \"required\": [\n          \"value\",\n          \"title-key\"\n        ],\n        \"additionalProperties\": false\n      }\n    },\n    \"program\": {\n      \"description\": \"The value names a program that WebCyclone or the plugin starts, its arguments or its environment (`git.path`, `terminal.shell-path`): only a person changes it, and an agent of the control API is refused (`control.person-only`). In `plugin.toml`: `program = true`; absent, false.\",\n      \"type\": \"boolean\"\n    }\n  },\n  \"required\": [\n    \"key\",\n    \"kind\",\n    \"default\",\n    \"description-key\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "tool-window",
        kind: Kind::Contribution,
        summary: "Extension point \"tool windows\": panels around the editor.",
        text: "Extension point \"tool windows\": panels around the editor. The plugin describes the content with data, the core draws it: a tree, a list, a text, a table or a form. A built-in plugin may draw a window itself (`native`).\n\nThe core asks for the content when it has to show it, and for a tree one level at a time, so a project with 100 thousand files costs as much as the part of it that is expanded. When the content changes, the plugin calls `refresh` and the core asks again.",
        script: "",
        table: Some(Table {
            name: "tool-window",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"title-key\": {\n      \"description\": \"Key of the title in the string resources.\",\n      \"type\": \"string\"\n    },\n    \"location\": {\n      \"description\": \"Where the window is placed until the user moves it.\\n\\nA side of the main window. Called `location` until 0.4.\",\n      \"type\": \"string\",\n      \"enum\": [\n        \"left\",\n        \"right\",\n        \"bottom\"\n      ]\n    },\n    \"icon\": {\n      \"description\": \"For the button of the window; absent means the title.\\n\\nWhat an icon stands for. Which picture it is, the core decides.\",\n      \"oneOf\": [\n        {\n          \"description\": \"The type of a file. The payload is its name or its path.\",\n          \"type\": \"object\",\n          \"properties\": {\n            \"file\": {\n              \"type\": \"string\"\n            }\n          },\n          \"required\": [\n            \"file\"\n          ],\n          \"additionalProperties\": false\n        },\n        {\n          \"const\": \"directory\"\n        },\n        {\n          \"type\": \"object\",\n          \"properties\": {\n            \"symbol\": {\n              \"description\": \"What a name stands for. It decides the icon.\\n\\n`text`: Everything else.\",\n              \"type\": \"string\",\n              \"enum\": [\n                \"file\",\n                \"directory\",\n                \"module\",\n                \"class\",\n                \"interface\",\n                \"type-alias\",\n                \"enum\",\n                \"enum-member\",\n                \"function\",\n                \"method\",\n                \"constructor\",\n                \"property\",\n                \"variable\",\n                \"constant\",\n                \"type-parameter\",\n                \"keyword\",\n                \"text\"\n              ]\n            }\n          },\n          \"required\": [\n            \"symbol\"\n          ],\n          \"additionalProperties\": false\n        },\n        {\n          \"type\": \"object\",\n          \"properties\": {\n            \"severity\": {\n              \"description\": \"`hint`: Not shown among the problems, only in the editor.\",\n              \"type\": \"string\",\n              \"enum\": [\n                \"error\",\n                \"warning\",\n                \"information\",\n                \"hint\"\n              ]\n            }\n          },\n          \"required\": [\n            \"severity\"\n          ],\n          \"additionalProperties\": false\n        },\n        {\n          \"type\": \"object\",\n          \"properties\": {\n            \"action\": {\n              \"description\": \"What a tool window or a button is for.\\n\\n`find`: What was found, such as the usages of a name.\\n\\n`run`: Starts something, such as a script.\\n\\n`stop`: Ends what runs.\\n\\n`branch`: A branch of a version control system.\\n\\n`stash`: Changes put aside.\\n\\n`package`: A package, such as one with a `package.json`.\\n\\n`script`: A script, such as one of `package.json`.\\n\\n`terminal`: A terminal, where the user types commands and programs run.\\n\\n`commit`: A commit of a version control system, and the window where one is made.\\n\\n`history`: The history of a version control system: its commits, as a log shows them.\\n\\n`plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.\\n\\n`sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.\\n\\n`disabled`: Turned off by a person.\\n\\n`locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.\\n\\n`draft`: Changes as its sources do, such as a plugin that runs from its sources.\\n\\n`frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.\\n\\n`add`: Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.\\n\\n`locate`: Shows where something is, such as the file of the editor in a tree.\",\n              \"type\": \"string\",\n              \"enum\": [\n                \"project\",\n                \"structure\",\n                \"problems\",\n                \"find\",\n                \"search\",\n                \"settings\",\n                \"refresh\",\n                \"expand-all\",\n                \"collapse-all\",\n                \"previous\",\n                \"next\",\n                \"close\",\n                \"run\",\n                \"stop\",\n                \"branch\",\n                \"tag\",\n                \"stash\",\n                \"package\",\n                \"script\",\n                \"terminal\",\n                \"commit\",\n                \"history\",\n                \"plugin\",\n                \"sleeping\",\n                \"disabled\",\n                \"locked\",\n                \"draft\",\n                \"frozen\",\n                \"add\",\n                \"locate\"\n              ]\n            }\n          },\n          \"required\": [\n            \"action\"\n          ],\n          \"additionalProperties\": false\n        },\n        {\n          \"description\": \"A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`. Added in 0.4.3.\",\n          \"type\": \"object\",\n          \"properties\": {\n            \"picture\": {\n              \"type\": \"string\"\n            }\n          },\n          \"required\": [\n            \"picture\"\n          ],\n          \"additionalProperties\": false\n        }\n      ]\n    },\n    \"toggle-command\": {\n      \"description\": \"The command that shows and hides the window: the plugin contributes it too, without required parameters. The button of the window runs it, so the button, a shortcut and Find Action are the same; usually it calls `toggle`.\",\n      \"type\": \"string\"\n    },\n    \"content\": {\n      \"description\": \"What the window shows and which function of `tool-window-handler` the core calls for it.\",\n      \"oneOf\": [\n        {\n          \"description\": \"`tree-children`\",\n          \"const\": \"tree\"\n        },\n        {\n          \"description\": \"`list-items`\",\n          \"const\": \"list\"\n        },\n        {\n          \"description\": \"`text`\",\n          \"const\": \"text\"\n        },\n        {\n          \"description\": \"`table-rows`. Added in 0.4.\",\n          \"type\": \"object\",\n          \"properties\": {\n            \"table\": {\n              \"description\": \"The columns of a table. The rows come from `tool-window-handler.table-rows` in pages, so a table of many thousands of rows costs a frame the rows in sight.\",\n              \"type\": \"object\",\n              \"properties\": {\n                \"columns\": {\n                  \"description\": \"At least one, the ids unique in the table (`tool-windows.invalid-table`).\",\n                  \"type\": \"array\",\n                  \"items\": {\n                    \"type\": \"object\",\n                    \"properties\": {\n                      \"id\": {\n                        \"description\": \"Unique in the table, such as `file`; `table-sort.by` and `check-change.cell` name it.\",\n                        \"type\": \"string\"\n                      },\n                      \"title-key\": {\n                        \"description\": \"Key of the title in the string resources.\",\n                        \"type\": \"string\"\n                      },\n                      \"kind\": {\n                        \"description\": \"What the cells of a column are. A cell of another kind is shown empty.\\n\\n`number`: Aligned to the right.\\n\\n`check`: A check box: the user checks it at once, and the plugin is told (`tool-window-event.checked`).\\n\\n`icon`: An icon, such as the state of something. Added in 0.4.\",\n                        \"type\": \"string\",\n                        \"enum\": [\n                          \"text\",\n                          \"number\",\n                          \"check\",\n                          \"icon\"\n                        ]\n                      },\n                      \"width\": {\n                        \"description\": \"In logical pixels; absent: the core decides. The user changes it.\",\n                        \"type\": \"integer\",\n                        \"minimum\": 0,\n                        \"maximum\": 4294967295\n                      },\n                      \"sortable\": {\n                        \"description\": \"A click on the title sorts the rows by the column: the core asks the plugin for the rows in that order.\",\n                        \"type\": \"boolean\"\n                      }\n                    },\n                    \"required\": [\n                      \"id\",\n                      \"title-key\",\n                      \"kind\"\n                    ],\n                    \"additionalProperties\": false\n                  }\n                }\n              },\n              \"additionalProperties\": false\n            }\n          },\n          \"required\": [\n            \"table\"\n          ],\n          \"additionalProperties\": false\n        },\n        {\n          \"description\": \"`form`. Added in 0.4.\",\n          \"const\": \"form\"\n        },\n        {\n          \"description\": \"None: a built-in plugin draws the window itself. It gives the core the view of the window with the id of the contribution outside of this contract; the core shows it where the window is. `refresh` and `select` do not apply to it (`tool-windows.wrong-content`); `show`, `toggle`, the button and the place are the same as for any window. Built-in plugins only (`contribution.trust`).\",\n          \"type\": \"object\",\n          \"properties\": {\n            \"native\": {\n              \"description\": \"A window that a built-in plugin draws.\",\n              \"type\": \"object\",\n              \"properties\": {\n                \"key-context\": {\n                  \"description\": \"A view with a key context takes the keystrokes before the key bindings while it has the focus: all of them but the ones with `cmd` and the ones of the bindings whose condition has this key, which the core sets while the focus is in the view. So the terminal names `terminal`, and a shell gets Escape, Ctrl+M and the arrows that a global binding would take. The key is not one of the core (`keymap.key-binding.context`, `tool-windows.invalid-key-context`). Absent: the bindings come first, as everywhere.\",\n                  \"type\": \"string\"\n                }\n              },\n              \"additionalProperties\": false\n            }\n          },\n          \"required\": [\n            \"native\"\n          ],\n          \"additionalProperties\": false\n        }\n      ]\n    },\n    \"open-at-start\": {\n      \"description\": \"Whether it is shown at its first appearance in the project, before the user or the plugin shows it. A window the project had before — its plugin registered again, turned off and on, installed again, the application started again — is shown or hidden as the person left it, hidden when nothing says that.\",\n      \"type\": \"boolean\"\n    },\n    \"actions\": {\n      \"description\": \"Buttons in the title of the window, in this order. A command that does not exist is not an error: the plugin that owns it may be absent, and the button is not shown. Where the command is not available, the button is inactive. A command with the parameter `element` gets the selected node, see `menus.menu-item.command`.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"description\": \"A button in the title of a tool window.\",\n        \"type\": \"object\",\n        \"properties\": {\n          \"command\": {\n            \"description\": \"A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. Its title is the tooltip of the button.\",\n            \"type\": \"string\"\n          },\n          \"icon\": {\n            \"description\": \"What an icon stands for. Which picture it is, the core decides.\",\n            \"oneOf\": [\n              {\n                \"description\": \"The type of a file. The payload is its name or its path.\",\n                \"type\": \"object\",\n                \"properties\": {\n                  \"file\": {\n                    \"type\": \"string\"\n                  }\n                },\n                \"required\": [\n                  \"file\"\n                ],\n                \"additionalProperties\": false\n              },\n              {\n                \"const\": \"directory\"\n              },\n              {\n                \"type\": \"object\",\n                \"properties\": {\n                  \"symbol\": {\n                    \"description\": \"What a name stands for. It decides the icon.\\n\\n`text`: Everything else.\",\n                    \"type\": \"string\",\n                    \"enum\": [\n                      \"file\",\n                      \"directory\",\n                      \"module\",\n                      \"class\",\n                      \"interface\",\n                      \"type-alias\",\n                      \"enum\",\n                      \"enum-member\",\n                      \"function\",\n                      \"method\",\n                      \"constructor\",\n                      \"property\",\n                      \"variable\",\n                      \"constant\",\n                      \"type-parameter\",\n                      \"keyword\",\n                      \"text\"\n                    ]\n                  }\n                },\n                \"required\": [\n                  \"symbol\"\n                ],\n                \"additionalProperties\": false\n              },\n              {\n                \"type\": \"object\",\n                \"properties\": {\n                  \"severity\": {\n                    \"description\": \"`hint`: Not shown among the problems, only in the editor.\",\n                    \"type\": \"string\",\n                    \"enum\": [\n                      \"error\",\n                      \"warning\",\n                      \"information\",\n                      \"hint\"\n                    ]\n                  }\n                },\n                \"required\": [\n                  \"severity\"\n                ],\n                \"additionalProperties\": false\n              },\n              {\n                \"type\": \"object\",\n                \"properties\": {\n                  \"action\": {\n                    \"description\": \"What a tool window or a button is for.\\n\\n`find`: What was found, such as the usages of a name.\\n\\n`run`: Starts something, such as a script.\\n\\n`stop`: Ends what runs.\\n\\n`branch`: A branch of a version control system.\\n\\n`stash`: Changes put aside.\\n\\n`package`: A package, such as one with a `package.json`.\\n\\n`script`: A script, such as one of `package.json`.\\n\\n`terminal`: A terminal, where the user types commands and programs run.\\n\\n`commit`: A commit of a version control system, and the window where one is made.\\n\\n`history`: The history of a version control system: its commits, as a log shows them.\\n\\n`plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.\\n\\n`sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.\\n\\n`disabled`: Turned off by a person.\\n\\n`locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.\\n\\n`draft`: Changes as its sources do, such as a plugin that runs from its sources.\\n\\n`frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.\\n\\n`add`: Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.\\n\\n`locate`: Shows where something is, such as the file of the editor in a tree.\",\n                    \"type\": \"string\",\n                    \"enum\": [\n                      \"project\",\n                      \"structure\",\n                      \"problems\",\n                      \"find\",\n                      \"search\",\n                      \"settings\",\n                      \"refresh\",\n                      \"expand-all\",\n                      \"collapse-all\",\n                      \"previous\",\n                      \"next\",\n                      \"close\",\n                      \"run\",\n                      \"stop\",\n                      \"branch\",\n                      \"tag\",\n                      \"stash\",\n                      \"package\",\n                      \"script\",\n                      \"terminal\",\n                      \"commit\",\n                      \"history\",\n                      \"plugin\",\n                      \"sleeping\",\n                      \"disabled\",\n                      \"locked\",\n                      \"draft\",\n                      \"frozen\",\n                      \"add\",\n                      \"locate\"\n                    ]\n                  }\n                },\n                \"required\": [\n                  \"action\"\n                ],\n                \"additionalProperties\": false\n              },\n              {\n                \"description\": \"A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`. Added in 0.4.3.\",\n                \"type\": \"object\",\n                \"properties\": {\n                  \"picture\": {\n                    \"type\": \"string\"\n                  }\n                },\n                \"required\": [\n                  \"picture\"\n                ],\n                \"additionalProperties\": false\n              }\n            ]\n          }\n        },\n        \"required\": [\n          \"command\",\n          \"icon\"\n        ],\n        \"additionalProperties\": false\n      }\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"title-key\",\n    \"location\",\n    \"toggle-command\",\n    \"content\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "theme",
        kind: Kind::Contribution,
        summary: "Extension point \"themes\": a color theme is data.",
        text: "Extension point \"themes\": a color theme is data.",
        script: "",
        table: Some(Table {
            name: "theme",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"name-key\": {\n      \"description\": \"Key of the name in the string resources.\",\n      \"type\": \"string\"\n    },\n    \"appearance\": {\n      \"type\": \"string\",\n      \"enum\": [\n        \"light\",\n        \"dark\"\n      ]\n    },\n    \"colors\": {\n      \"description\": \"A role that is not listed keeps the color the core has for this appearance. For some roles it is the color of another role of the same theme: the role says which.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"object\",\n        \"properties\": {\n          \"role\": {\n            \"description\": \"What a color is used for.\\n\\n`background`: The window behind everything else.\\n\\n`muted-foreground`: Text of secondary importance, such as a description.\\n\\n`accent`: The color that marks what is active: a default button, the focused tab.\\n\\n`focus-border`: The ring around the focused element.\\n\\n`selection`: Selected text.\\n\\n`panel-background`: Tool windows.\\n\\n`row-hover-background`: A row of a tree or a list.\\n\\n`popup-background`: Menus, palettes and hints.\\n\\n`muted-background`: Behind what stands back, such as the folded lines of a difference.\\n\\n`vcs-added`: The name of a file in a tree or on a tab by its state in the version control system (`vcs`). Without them: `success`, `info`, `muted-foreground`, `info`, `error`, `warning`, `error`.\\n\\n`graph1`: The lines of the graph of the log, one for each branch, round, on `panel-background`.\\n\\n`terminal-foreground`: The terminal. Its text and what is behind it; without them `foreground` and `background`.\\n\\n`terminal-cursor`: Without it `caret`.\\n\\n`terminal-selection`: Without it `selection`.\\n\\n`ansi-black`: The 16 colors that programs name by number, 0 to 15.\",\n            \"type\": \"string\",\n            \"enum\": [\n              \"background\",\n              \"foreground\",\n              \"muted-foreground\",\n              \"border\",\n              \"accent\",\n              \"accent-foreground\",\n              \"focus-border\",\n              \"selection\",\n              \"caret\",\n              \"link\",\n              \"panel-background\",\n              \"panel-foreground\",\n              \"title-bar-background\",\n              \"status-bar-background\",\n              \"tab-bar-background\",\n              \"tab-active-background\",\n              \"tab-active-foreground\",\n              \"row-hover-background\",\n              \"row-selected-background\",\n              \"popup-background\",\n              \"popup-foreground\",\n              \"input-border\",\n              \"scrollbar\",\n              \"error\",\n              \"warning\",\n              \"success\",\n              \"info\",\n              \"muted-background\",\n              \"vcs-added\",\n              \"vcs-modified\",\n              \"vcs-deleted\",\n              \"vcs-renamed\",\n              \"vcs-untracked\",\n              \"vcs-ignored\",\n              \"vcs-conflicted\",\n              \"graph1\",\n              \"graph2\",\n              \"graph3\",\n              \"graph4\",\n              \"graph5\",\n              \"graph6\",\n              \"graph7\",\n              \"graph8\",\n              \"terminal-foreground\",\n              \"terminal-background\",\n              \"terminal-cursor\",\n              \"terminal-selection\",\n              \"ansi-black\",\n              \"ansi-red\",\n              \"ansi-green\",\n              \"ansi-yellow\",\n              \"ansi-blue\",\n              \"ansi-magenta\",\n              \"ansi-cyan\",\n              \"ansi-white\",\n              \"ansi-bright-black\",\n              \"ansi-bright-red\",\n              \"ansi-bright-green\",\n              \"ansi-bright-yellow\",\n              \"ansi-bright-blue\",\n              \"ansi-bright-magenta\",\n              \"ansi-bright-cyan\",\n              \"ansi-bright-white\"\n            ]\n          },\n          \"color\": {\n            \"type\": \"object\",\n            \"properties\": {\n              \"red\": {\n                \"type\": \"integer\",\n                \"minimum\": 0,\n                \"maximum\": 255\n              },\n              \"green\": {\n                \"type\": \"integer\",\n                \"minimum\": 0,\n                \"maximum\": 255\n              },\n              \"blue\": {\n                \"type\": \"integer\",\n                \"minimum\": 0,\n                \"maximum\": 255\n              },\n              \"alpha\": {\n                \"type\": \"integer\",\n                \"minimum\": 0,\n                \"maximum\": 255\n              }\n            },\n            \"required\": [\n              \"red\",\n              \"green\",\n              \"blue\",\n              \"alpha\"\n            ],\n            \"additionalProperties\": false\n          }\n        },\n        \"required\": [\n          \"role\",\n          \"color\"\n        ],\n        \"additionalProperties\": false\n      }\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"name-key\",\n    \"appearance\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "menu-item",
        kind: Kind::Contribution,
        summary: "Extension point \"menu items\": commands in the menus that the right button opens, and in the one of the button \"⋮\" in the title of a tool window.",
        text: "Extension point \"menu items\": commands in the menus that the right button opens, and in the one of the button \"⋮\" in the title of a tool window.",
        script: "",
        table: Some(Table {
            name: "menu-item",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"command\": {\n      \"description\": \"A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. A command that does not exist is not an error: the plugin that owns it may be absent, and the item is not shown. Where the command is not available, the item is inactive.\\n\\nIn the menu of a tool window a command that has the parameter `element` of the kind `text` gets the id of the node or the list item that the menu was opened for. No other parameter may be required.\\n\\nThe same command run otherwise while the focus is in the tool window, by its keys, by a button of the window (`tool-window.actions`) or from Find Action, gets the selected node or list item; without one it gets no `element`. So the parameter is not required.\",\n      \"type\": \"string\"\n    },\n    \"menu\": {\n      \"oneOf\": [\n        {\n          \"const\": \"editor\"\n        },\n        {\n          \"description\": \"The payload is the id of the window.\",\n          \"type\": \"object\",\n          \"properties\": {\n            \"tool-window\": {\n              \"type\": \"string\"\n            }\n          },\n          \"required\": [\n            \"tool-window\"\n          ],\n          \"additionalProperties\": false\n        },\n        {\n          \"description\": \"The menu of the button \\\"⋮\\\" in the title of a tool window: what is about the window and not about a row of it. The core draws the button when the menu has an item. Added in 0.4.2.\",\n          \"type\": \"object\",\n          \"properties\": {\n            \"tool-window-title\": {\n              \"description\": \"An item of the menu in the title of a tool window.\",\n              \"type\": \"object\",\n              \"properties\": {\n                \"window\": {\n                  \"description\": \"The id of the window.\",\n                  \"type\": \"string\"\n                },\n                \"setting\": {\n                  \"description\": \"The key of a setting that is yes or no: the item has a check mark while it is yes. The command turns it. A setting that does not exist gives no mark.\",\n                  \"type\": \"string\"\n                },\n                \"value\": {\n                  \"description\": \"The item is one of several to choose from: it has the mark while the setting, which is a text, is this value, and the command sets it.\",\n                  \"type\": \"string\"\n                }\n              },\n              \"required\": [\n                \"window\"\n              ],\n              \"additionalProperties\": false\n            }\n          },\n          \"required\": [\n            \"tool-window-title\"\n          ],\n          \"additionalProperties\": false\n        }\n      ]\n    },\n    \"group\": {\n      \"description\": \"Items of one group are together; the groups with smaller numbers come first. The ones of the core are tens: 10, 20 and so on.\",\n      \"type\": \"integer\",\n      \"minimum\": -2147483648,\n      \"maximum\": 2147483647\n    },\n    \"order\": {\n      \"description\": \"The items of a group with smaller numbers come first, then the ones that were added earlier.\",\n      \"type\": \"integer\",\n      \"minimum\": -2147483648,\n      \"maximum\": 2147483647\n    }\n  },\n  \"required\": [\n    \"command\",\n    \"menu\",\n    \"group\",\n    \"order\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "document-listener",
        kind: Kind::Contribution,
        summary: "The plugin is told about the documents of some languages: opened, changed, saved, closed (`document-handler.event`).",
        text: "The plugin is told about the documents of some languages: opened, changed, saved, closed (`document-handler.event`). Without one a plugin hears nothing of documents. A document of its languages that opens wakes a plugin that sleeps.",
        script: "",
        table: Some(Table {
            name: "document-listener",
            schema: "{\n  \"description\": \"The plugin is told about the documents of some languages: opened, changed, saved, closed (`document-handler.event`). Without one a plugin hears nothing of documents. A document of its languages that opens wakes a plugin that sleeps.\",\n  \"type\": \"object\",\n  \"properties\": {\n    \"languages\": {\n      \"description\": \"The languages of the documents, see `documents`; empty means all of them.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\"\n      }\n    },\n    \"selections\": {\n      \"description\": \"Whether the plugin is told that the caret or the selection of the active editor moved (`document-event.selection-changed`). Added in 0.4.\",\n      \"type\": \"boolean\"\n    }\n  },\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "project-listener",
        kind: Kind::Contribution,
        summary: "The plugin is told about the project: that it is trusted or not any more, which files changed on the disk (with `file-changes`), what to look at again (`project-handler.event`).",
        text: "The plugin is told about the project: that it is trusted or not any more, which files changed on the disk (with `file-changes`), what to look at again (`project-handler.event`). These events do not wake a plugin that sleeps: it hears them from the time something else wakes it — its command, its window, a file of the project that `activation` names — and reads the state then.",
        script: "",
        table: Some(Table {
            name: "project-listener",
            schema: "{\n  \"description\": \"The plugin is told about the project: that it is trusted or not any more, which files changed on the disk (with `file-changes`), what to look at again (`project-handler.event`). These events do not wake a plugin that sleeps: it hears them from the time something else wakes it — its command, its window, a file of the project that `activation` names — and reads the state then.\",\n  \"type\": \"object\",\n  \"properties\": {\n    \"file-changes\": {\n      \"description\": \"Whether the plugin is told about changes of files. It is told about the rest anyway, the end of its programs too.\",\n      \"type\": \"boolean\"\n    }\n  },\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "language-provider",
        kind: Kind::Contribution,
        summary: "What a plugin knows about the code in some languages; the core asks it with the functions of `language-handler` that its features name.",
        text: "What a plugin knows about the code in some languages; the core asks it with the functions of `language-handler` that its features name. A provider of a third-party plugin has no feature or only `code-actions`: it publishes diagnostics (`diagnostics.publish`) as the id of the provider and gives the quick fixes of them; completions, navigation and the rest come from language servers (`language-server`).",
        script: "",
        table: Some(Table {
            name: "language-provider",
            schema: "{\n  \"description\": \"What a plugin knows about the code in some languages; the core asks it with the functions of `language-handler` that its features name. A provider of a third-party plugin has no feature or only `code-actions`: it publishes diagnostics (`diagnostics.publish`) as the id of the provider and gives the quick fixes of them; completions, navigation and the rest come from language servers (`language-server`).\",\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"languages\": {\n      \"description\": \"See `documents`; empty means all of them.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\"\n      }\n    },\n    \"features\": {\n      \"type\": \"array\",\n      \"items\": {\n        \"description\": \"What a provider can be asked, a function of `language-handler` each.\\n\\n`completion`: `complete` and `resolve-completion`\\n\\n`signatures`: `signatures`\\n\\n`declaration`: `locate` with `declaration`\\n\\n`implementation`: `locate` with `implementation`\\n\\n`type-definition`: `locate` with `type-definition`\\n\\n`usages`: `locate` with `usages`\\n\\n`rename`: `prepare-rename` and `rename`\\n\\n`code-actions`: `code-actions` and `resolve-code-action`\\n\\n`formatting`: `format`\\n\\n`document-symbols`: `document-symbols`\\n\\n`line-marks`: `line-marks`. A provider with it has `implementation` too: a click on a mark of what is below asks `locate` with `implementation`.\\n\\n`document-highlights`: The uses of a name in its document. Built-in plugins only, in a `language-server` too: the client of the servers asks every server that knows them.\\n\\n`completion-stops`: The places that a completion leaves to fill in. Built-in plugins only, as `document-highlights`.\\n\\n`inlay-hints`: The names of parameters and the types that the editor may show between the words. Built-in plugins only, as `document-highlights`.\\n\\n`call-hierarchy`: Who calls a function and whom it calls. Built-in plugins only, as `document-highlights`.\\n\\n`type-hierarchy`: What a type inherits from and what inherits from it. Built-in plugins only, as `document-highlights`.\\n\\n`code-action-previews`: What an action of `code-actions` would change, before it is chosen. Built-in plugins only, as `document-highlights`.\\n\\n`members`: The members of the types of a document, also the inherited ones. Built-in plugins only, as `document-highlights`.\\n\\n`source-definitions`: The code behind a name whose declaration has none. Built-in plugins only, as `document-highlights`.\",\n        \"type\": \"string\",\n        \"enum\": [\n          \"completion\",\n          \"hover\",\n          \"signatures\",\n          \"declaration\",\n          \"implementation\",\n          \"type-definition\",\n          \"usages\",\n          \"rename\",\n          \"code-actions\",\n          \"formatting\",\n          \"document-symbols\",\n          \"line-marks\",\n          \"document-highlights\",\n          \"completion-stops\",\n          \"inlay-hints\",\n          \"call-hierarchy\",\n          \"type-hierarchy\",\n          \"code-action-previews\",\n          \"members\",\n          \"source-definitions\"\n        ]\n      }\n    },\n    \"completion-triggers\": {\n      \"description\": \"Typing one of these characters asks for completions, as typing a name does; one character each.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\"\n      }\n    },\n    \"signature-triggers\": {\n      \"description\": \"Typing one of these characters asks for the signature; one character each.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\"\n      }\n    }\n  },\n  \"required\": [\n    \"id\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "search-source",
        kind: Kind::Contribution,
        summary: "Extension point \"search sources\": where the results of Search Everywhere and of Find in Files come from.",
        text: "Extension point \"search sources\": where the results of Search Everywhere and of Find in Files come from.",
        script: "",
        table: Some(Table {
            name: "search-source",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"kind\": {\n      \"description\": \"The tabs of Search Everywhere. Find in Files asks the sources of the kind `text`.\",\n      \"type\": \"string\",\n      \"enum\": [\n        \"files\",\n        \"symbols\",\n        \"actions\",\n        \"text\"\n      ]\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"kind\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "status-item",
        kind: Kind::Contribution,
        summary: "Extension point \"status items\": texts in the status bar.",
        text: "Extension point \"status items\": texts in the status bar.",
        script: "",
        table: Some(Table {
            name: "status-item",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"side\": {\n      \"type\": \"string\",\n      \"enum\": [\n        \"left\",\n        \"right\"\n      ]\n    },\n    \"order\": {\n      \"description\": \"Of the items of one side the ones with a smaller number are closer to the edge of the window; the ones of the core are tens: 10, 20 and so on.\",\n      \"type\": \"integer\",\n      \"minimum\": -2147483648,\n      \"maximum\": 2147483647\n    },\n    \"initial\": {\n      \"description\": \"What the item shows until the plugin calls `update`, such as before a third-party plugin is woken: data of the manifest, no code runs for it. Its command wakes the plugin. Absent: nothing is shown until then. Added in 0.4.\",\n      \"type\": \"object\",\n      \"properties\": {\n        \"text\": {\n          \"description\": \"A word or two: of more than 60 characters of a third-party plugin a part is shown. The tooltip says the rest.\\n\\nA text of the plugin's string resources. `%{name}` in it is replaced with the value of the argument `name`. The values are data, such as the name of a file or a version: they are shown as they are.\",\n          \"type\": \"object\",\n          \"properties\": {\n            \"key\": {\n              \"type\": \"string\"\n            },\n            \"arguments\": {\n              \"type\": \"array\",\n              \"items\": {\n                \"type\": \"object\",\n                \"properties\": {\n                  \"name\": {\n                    \"type\": \"string\"\n                  },\n                  \"value\": {\n                    \"type\": \"string\"\n                  }\n                },\n                \"required\": [\n                  \"name\",\n                  \"value\"\n                ],\n                \"additionalProperties\": false\n              }\n            }\n          },\n          \"required\": [\n            \"key\"\n          ],\n          \"additionalProperties\": false\n        },\n        \"tooltip\": {\n          \"description\": \"Shown when the pointer is over the item.\\n\\nA text of the plugin's string resources. `%{name}` in it is replaced with the value of the argument `name`. The values are data, such as the name of a file or a version: they are shown as they are.\",\n          \"type\": \"object\",\n          \"properties\": {\n            \"key\": {\n              \"type\": \"string\"\n            },\n            \"arguments\": {\n              \"type\": \"array\",\n              \"items\": {\n                \"type\": \"object\",\n                \"properties\": {\n                  \"name\": {\n                    \"type\": \"string\"\n                  },\n                  \"value\": {\n                    \"type\": \"string\"\n                  }\n                },\n                \"required\": [\n                  \"name\",\n                  \"value\"\n                ],\n                \"additionalProperties\": false\n              }\n            }\n          },\n          \"required\": [\n            \"key\"\n          ],\n          \"additionalProperties\": false\n        },\n        \"level\": {\n          \"description\": \"`busy`: Something is going on: the core shows that it is.\",\n          \"type\": \"string\",\n          \"enum\": [\n            \"normal\",\n            \"busy\",\n            \"warning\",\n            \"error\"\n          ]\n        },\n        \"command\": {\n          \"description\": \"Run when the user presses the item. A command that shows a list of choices above the item calls `pick-lists.show` with the anchor `status-item`.\",\n          \"type\": \"string\"\n        },\n        \"icon\": {\n          \"description\": \"Shown before the text.\\n\\nWhat an icon stands for. Which picture it is, the core decides.\",\n          \"oneOf\": [\n            {\n              \"description\": \"The type of a file. The payload is its name or its path.\",\n              \"type\": \"object\",\n              \"properties\": {\n                \"file\": {\n                  \"type\": \"string\"\n                }\n              },\n              \"required\": [\n                \"file\"\n              ],\n              \"additionalProperties\": false\n            },\n            {\n              \"const\": \"directory\"\n            },\n            {\n              \"type\": \"object\",\n              \"properties\": {\n                \"symbol\": {\n                  \"description\": \"What a name stands for. It decides the icon.\\n\\n`text`: Everything else.\",\n                  \"type\": \"string\",\n                  \"enum\": [\n                    \"file\",\n                    \"directory\",\n                    \"module\",\n                    \"class\",\n                    \"interface\",\n                    \"type-alias\",\n                    \"enum\",\n                    \"enum-member\",\n                    \"function\",\n                    \"method\",\n                    \"constructor\",\n                    \"property\",\n                    \"variable\",\n                    \"constant\",\n                    \"type-parameter\",\n                    \"keyword\",\n                    \"text\"\n                  ]\n                }\n              },\n              \"required\": [\n                \"symbol\"\n              ],\n              \"additionalProperties\": false\n            },\n            {\n              \"type\": \"object\",\n              \"properties\": {\n                \"severity\": {\n                  \"description\": \"`hint`: Not shown among the problems, only in the editor.\",\n                  \"type\": \"string\",\n                  \"enum\": [\n                    \"error\",\n                    \"warning\",\n                    \"information\",\n                    \"hint\"\n                  ]\n                }\n              },\n              \"required\": [\n                \"severity\"\n              ],\n              \"additionalProperties\": false\n            },\n            {\n              \"type\": \"object\",\n              \"properties\": {\n                \"action\": {\n                  \"description\": \"What a tool window or a button is for.\\n\\n`find`: What was found, such as the usages of a name.\\n\\n`run`: Starts something, such as a script.\\n\\n`stop`: Ends what runs.\\n\\n`branch`: A branch of a version control system.\\n\\n`stash`: Changes put aside.\\n\\n`package`: A package, such as one with a `package.json`.\\n\\n`script`: A script, such as one of `package.json`.\\n\\n`terminal`: A terminal, where the user types commands and programs run.\\n\\n`commit`: A commit of a version control system, and the window where one is made.\\n\\n`history`: The history of a version control system: its commits, as a log shows them.\\n\\n`plugin`: A plugin, and the window of the plugins. Added in 0.4, as the ones below.\\n\\n`sleeping`: Waits for the first thing that needs it, such as a plugin whose code has not run.\\n\\n`disabled`: Turned off by a person.\\n\\n`locked`: Kept closed until a person trusts it, such as a plugin of a project that is not trusted.\\n\\n`draft`: Changes as its sources do, such as a plugin that runs from its sources.\\n\\n`frozen`: Does not change as its sources do, such as a plugin that runs from its snapshot.\\n\\n`add`: Makes something new, such as a file or a directory. Added in 0.4.2, as the one below.\\n\\n`locate`: Shows where something is, such as the file of the editor in a tree.\",\n                  \"type\": \"string\",\n                  \"enum\": [\n                    \"project\",\n                    \"structure\",\n                    \"problems\",\n                    \"find\",\n                    \"search\",\n                    \"settings\",\n                    \"refresh\",\n                    \"expand-all\",\n                    \"collapse-all\",\n                    \"previous\",\n                    \"next\",\n                    \"close\",\n                    \"run\",\n                    \"stop\",\n                    \"branch\",\n                    \"tag\",\n                    \"stash\",\n                    \"package\",\n                    \"script\",\n                    \"terminal\",\n                    \"commit\",\n                    \"history\",\n                    \"plugin\",\n                    \"sleeping\",\n                    \"disabled\",\n                    \"locked\",\n                    \"draft\",\n                    \"frozen\",\n                    \"add\",\n                    \"locate\"\n                  ]\n                }\n              },\n              \"required\": [\n                \"action\"\n              ],\n              \"additionalProperties\": false\n            },\n            {\n              \"description\": \"A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`. Added in 0.4.3.\",\n              \"type\": \"object\",\n              \"properties\": {\n                \"picture\": {\n                  \"type\": \"string\"\n                }\n              },\n              \"required\": [\n                \"picture\"\n              ],\n              \"additionalProperties\": false\n            }\n          ]\n        }\n      },\n      \"required\": [\n        \"text\",\n        \"level\"\n      ],\n      \"additionalProperties\": false\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"side\",\n    \"order\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "notification",
        kind: Kind::Contribution,
        summary: "Extension point \"notifications\": messages that the user can act on.",
        text: "Extension point \"notifications\": messages that the user can act on.",
        script: "",
        table: Some(Table {
            name: "notification",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"severity\": {\n      \"description\": \"`hint`: Not shown among the problems, only in the editor.\",\n      \"type\": \"string\",\n      \"enum\": [\n        \"error\",\n        \"warning\",\n        \"information\",\n        \"hint\"\n      ]\n    },\n    \"text-key\": {\n      \"description\": \"Key of the text in the string resources.\",\n      \"type\": \"string\"\n    },\n    \"actions\": {\n      \"description\": \"The buttons, the main one first.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"object\",\n        \"properties\": {\n          \"title-key\": {\n            \"description\": \"Key of the title in the string resources.\",\n            \"type\": \"string\"\n          },\n          \"command\": {\n            \"description\": \"Run without arguments when the user presses the button, which also hides the notification. A command of the plugin or `editor.open-file` for a third-party plugin (`contribution.foreign-command`), of any plugin or of the core for a built-in one. The person who presses it waits for the plugin: its command may ask them something (`dialogs`).\",\n            \"type\": \"string\"\n          }\n        },\n        \"required\": [\n          \"title-key\",\n          \"command\"\n        ],\n        \"additionalProperties\": false\n      }\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"severity\",\n    \"text-key\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "process",
        kind: Kind::Contribution,
        summary: "Extension point \"processes\": other programs, such as a linter or a script that a task runs.",
        text: "Extension point \"processes\": other programs, such as a linter or a script that a task runs. Open to third-party plugins since 0.4, with two rules: the program of `start` is one that the permission `processes` names, compared as `process-command.program` writes it (`permissions.not-granted`), and the process gets a clean environment: of the application's variables only `PATH`, `HOME`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE` and `TERM`, with `PATH` the one of the shell of the user (see `start`), then the changes of the command. The contribution owns the process, the call names the program.\n\nWhat a process reads and writes is bytes, `Uint8Array` in TypeScript: `new TextEncoder().encode(text)` gives the bytes of a text in UTF-8, and one `TextDecoder` for an output gives the text of its parts, `decode(part, { stream: true })` — a letter may be cut between two of them.\n\nA process belongs to a contribution. When that is removed and when the application quits, the core closes the input of the process and 50 ms later ends it; a process with a pseudoterminal is ended without the end of its input, which would end a shell that does not pass its hang-up on to its jobs.\n\nA process leads a process group of its own, and the core ends the whole group: what the program started does not outlive it, such as the `ssh` of a `git` that is killed. A program that leaves its group on purpose, such as a daemon, does. The end of a process without a pseudoterminal is `SIGTERM` to its group, so that the program cleans up after itself (`git` removes its `index.lock`), and `SIGKILL` 300 ms later (30 ms when the application quits; 5 s for a process to finish before leaving, also when the application quits, so that it cleans up on a busy machine) or when it has ended. Nobody waits for that time. The end of a process with a pseudoterminal is `SIGHUP` to its program and to the group in the foreground, and 2 s later (30 ms when the application quits), if the program has not left, `SIGKILL` to them and `SIGHUP` to the other groups of its session, whose jobs the program could not end.",
        script: "",
        table: Some(Table {
            name: "process",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    }\n  },\n  \"required\": [\n    \"id\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "pick-list",
        kind: Kind::Contribution,
        summary: "Extension point \"pick lists\": a short list of choices with a field to filter it, such as the branches of the repository.",
        text: "Extension point \"pick lists\": a short list of choices with a field to filter it, such as the branches of the repository. The plugin gives the items when the list is shown; the core draws the list, filters it by what the user types and runs the command of the chosen item.\n\nOpen to third-party plugins since 0.4: the core writes the name of the plugin that shows a list over it, so that a plugin does not pass for the application.",
        script: "",
        table: Some(Table {
            name: "pick-list",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"title-key\": {\n      \"description\": \"Key of the title in the string resources: a list in the middle of the window shows it, a screen reader says it.\",\n      \"type\": \"string\"\n    },\n    \"placeholder-key\": {\n      \"description\": \"Key of the text in the empty field.\",\n      \"type\": \"string\"\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"title-key\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "text-prompt",
        kind: Kind::Contribution,
        summary: "A field where the user types one line, such as the name of a new branch: `ask-text` shows it, and Enter runs a command of the plugin with what the user typed.",
        text: "A field where the user types one line, such as the name of a new branch: `ask-text` shows it, and Enter runs a command of the plugin with what the user typed. The core writes the name of the plugin in the dialog.",
        script: "",
        table: Some(Table {
            name: "text-prompt",
            schema: "{\n  \"description\": \"A field where the user types one line, such as the name of a new branch: `ask-text` shows it, and Enter runs a command of the plugin with what the user typed. The core writes the name of the plugin in the dialog.\",\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"title-key\": {\n      \"description\": \"Key of the title in the string resources.\",\n      \"type\": \"string\"\n    },\n    \"placeholder-key\": {\n      \"description\": \"Key of the text in the empty field.\",\n      \"type\": \"string\"\n    },\n    \"command\": {\n      \"description\": \"A command of the plugin with the parameter `text` of the kind `text` (`dialogs.invalid-prompt`): it gets what the user typed, also nothing, when the user presses Enter. Escape runs nothing.\",\n      \"type\": \"string\"\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"title-key\",\n    \"command\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "confirmation",
        kind: Kind::Contribution,
        summary: "A question whether to do something that cannot be undone, such as deleting a stash: `confirm` shows it, and its button runs a command of the plugin.",
        text: "A question whether to do something that cannot be undone, such as deleting a stash: `confirm` shows it, and its button runs a command of the plugin. The core writes the name of the plugin in the dialog. Added in 0.4.",
        script: "",
        table: Some(Table {
            name: "confirmation",
            schema: "{\n  \"description\": \"A question whether to do something that cannot be undone, such as deleting a stash: `confirm` shows it, and its button runs a command of the plugin. The core writes the name of the plugin in the dialog. Added in 0.4.\",\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"title-key\": {\n      \"description\": \"Key of the title in the string resources.\",\n      \"type\": \"string\"\n    },\n    \"text-key\": {\n      \"description\": \"Key of the question; `%{name}` in it is replaced with the `texts` of `confirm`, such as the name of the stash.\",\n      \"type\": \"string\"\n    },\n    \"confirm-key\": {\n      \"description\": \"Key of the title of the button that does it, such as \\\"Delete\\\". The button is drawn as dangerous; Return and Escape press Cancel.\",\n      \"type\": \"string\"\n    },\n    \"command\": {\n      \"description\": \"A command of the plugin (`dialogs.invalid-confirmation`): run with the `arguments` of `confirm` when the user presses the button. Cancel runs nothing.\",\n      \"type\": \"string\"\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"title-key\",\n    \"text-key\",\n    \"confirm-key\",\n    \"command\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "language",
        kind: Kind::Contribution,
        summary: "A language of documents that the core does not have, such as TOML.",
        text: "A language of documents that the core does not have, such as TOML. A file gets it by its name, see `documents.language-of`; the editor colors it with the grammar, the language servers of it and the listeners to it are told about it.",
        script: "",
        table: Some(Table {
            name: "language",
            schema: "{\n  \"description\": \"A language of documents that the core does not have, such as TOML. A file gets it by its name, see `documents.language-of`; the editor colors it with the grammar, the language servers of it and the listeners to it are told about it.\",\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"How documents, listeners and conditions call it: one segment, lowercase letters, digits and single dashes, not a built-in language nor one of another plugin (`languages.taken`): `toml`. It does not start with the id of the plugin.\",\n      \"type\": \"string\"\n    },\n    \"name-key\": {\n      \"description\": \"Key of its name in the string resources.\",\n      \"type\": \"string\"\n    },\n    \"extensions\": {\n      \"description\": \"Without the dot, lowercase: `toml`. Not one of a built-in language nor of another plugin (`languages.taken`).\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\"\n      }\n    },\n    \"file-names\": {\n      \"description\": \"Whole names of files that are in the language whatever their extension: `Cargo.lock`. The same rule.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\"\n      }\n    },\n    \"comment\": {\n      \"description\": \"What starts a comment that goes to the end of its line, for Comment Line: `#`.\",\n      \"type\": \"string\"\n    },\n    \"block-comment\": {\n      \"description\": \"What starts and ends a comment, for Comment Block: `/*` and `*/`.\\n\\nAn opening and a closing part, each not empty.\",\n      \"type\": \"object\",\n      \"properties\": {\n        \"open\": {\n          \"type\": \"string\"\n        },\n        \"close\": {\n          \"type\": \"string\"\n        }\n      },\n      \"required\": [\n        \"open\",\n        \"close\"\n      ],\n      \"additionalProperties\": false\n    },\n    \"brackets\": {\n      \"description\": \"What the editor matches and highlights as brackets: `[` and `]`.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"description\": \"An opening and a closing part, each not empty.\",\n        \"type\": \"object\",\n        \"properties\": {\n          \"open\": {\n            \"type\": \"string\"\n          },\n          \"close\": {\n            \"type\": \"string\"\n          }\n        },\n        \"required\": [\n          \"open\",\n          \"close\"\n        ],\n        \"additionalProperties\": false\n      }\n    },\n    \"auto-closing\": {\n      \"description\": \"What the editor closes when the user types the opening part: `\\\"` and `\\\"`.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"description\": \"An opening and a closing part, each not empty.\",\n        \"type\": \"object\",\n        \"properties\": {\n          \"open\": {\n            \"type\": \"string\"\n          },\n          \"close\": {\n            \"type\": \"string\"\n          }\n        },\n        \"required\": [\n          \"open\",\n          \"close\"\n        ],\n        \"additionalProperties\": false\n      }\n    },\n    \"grammar\": {\n      \"description\": \"The colors and the folds of the text. Absent: the text has none, the rest works.\\n\\nA grammar of tree-sitter and its queries in the folder of the plugin; paths relative to the folder, `/` between the names, without `.` and `..` (`languages.invalid-grammar`). The host runs it in WASM with the limits of a plugin: no code of a plugin runs natively.\",\n      \"type\": \"object\",\n      \"properties\": {\n        \"module\": {\n          \"description\": \"The module: the runtime of tree-sitter with the grammar, built to WASM (`wasm32-wasip1`). Neither WebCyclone nor its control API builds one: it is made from the grammar outside of WebCyclone, with the tools of tree-sitter and a compiler for WASI. Without a grammar the language works, without colors.\",\n          \"type\": \"string\"\n        },\n        \"highlights\": {\n          \"description\": \"The query of the highlights, `.scm`, with the captures of tree-sitter such as `@keyword`, `@string`.\",\n          \"type\": \"string\"\n        },\n        \"folds\": {\n          \"description\": \"The query of what folds, `.scm`; absent: nothing folds.\",\n          \"type\": \"string\"\n        },\n        \"structure\": {\n          \"description\": \"The query of what the window Structure shows, `.scm`, as the file `tags.scm` of a published grammar: `@definition.function` over a declaration and `@name` over its name; absent: nothing is shown. Added in 0.4.3.\",\n          \"type\": \"string\"\n        },\n        \"injections\": {\n          \"description\": \"The query of the pieces that are written in another language, `.scm`, as the file `injections.scm` of a published grammar: `@injection.content`, with `@injection.language` or `#set! injection.language`; absent: there are none. Added in 0.4.3.\",\n          \"type\": \"string\"\n        }\n      },\n      \"required\": [\n        \"module\",\n        \"highlights\"\n      ],\n      \"additionalProperties\": false\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"name-key\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "language-server",
        kind: Kind::Contribution,
        summary: "Extension point \"language servers\": a server of the Language Server Protocol for some languages, which the built-in client of the core starts, talks to and stops.",
        text: "Extension point \"language servers\": a server of the Language Server Protocol for some languages, which the built-in client of the core starts, talks to and stops. The plugin describes it with data; no code of the plugin takes part, and the core asks it as a language provider of the same plugin. Open to third-party plugins: the server is a program of the system with the rights of the user, so it needs the permission `processes` with its program, and one with a download needs `network` with the host of its address; a server of the project starts only while the project is trusted.",
        script: "",
        table: Some(Table {
            name: "language-server",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    },\n    \"title-key\": {\n      \"description\": \"Key of its name in the string resources: the status bar and the errors say it.\",\n      \"type\": \"string\"\n    },\n    \"languages\": {\n      \"description\": \"At least one, see `documents`: a built-in language or one of a `language` contribution.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\"\n      }\n    },\n    \"program\": {\n      \"description\": \"Where the program of a server comes from.\",\n      \"oneOf\": [\n        {\n          \"type\": \"object\",\n          \"properties\": {\n            \"command\": {\n              \"type\": \"object\",\n              \"properties\": {\n                \"program\": {\n                  \"description\": \"A name looked for in `PATH` or an absolute path (`system`), a path relative to the folder of the plugin (`plugin`) or to the root of the project (`project`), `/` between the names, without `..` (`language-servers.invalid-program`).\",\n                  \"type\": \"string\"\n                },\n                \"place\": {\n                  \"description\": \"`project`: Only while the project is trusted.\",\n                  \"type\": \"string\",\n                  \"enum\": [\n                    \"system\",\n                    \"plugin\",\n                    \"project\"\n                  ]\n                },\n                \"arguments\": {\n                  \"description\": \"Such as `--stdio`.\",\n                  \"type\": \"array\",\n                  \"items\": {\n                    \"type\": \"string\"\n                  }\n                }\n              },\n              \"required\": [\n                \"program\",\n                \"place\"\n              ],\n              \"additionalProperties\": false\n            }\n          },\n          \"required\": [\n            \"command\"\n          ],\n          \"additionalProperties\": false\n        },\n        {\n          \"description\": \"Pinned: the address and the checksum are in the manifest.\",\n          \"type\": \"object\",\n          \"properties\": {\n            \"download\": {\n              \"type\": \"object\",\n              \"properties\": {\n                \"url\": {\n                  \"description\": \"Starts with `https://`.\",\n                  \"type\": \"string\"\n                },\n                \"sha512\": {\n                  \"description\": \"Of the file, in base64, as npm writes it: 88 characters.\",\n                  \"type\": \"string\"\n                },\n                \"content\": {\n                  \"description\": \"`file`: Stays as it is.\\n\\n`tar-gz`: Is unpacked.\",\n                  \"type\": \"string\",\n                  \"enum\": [\n                    \"file\",\n                    \"tar-gz\"\n                  ]\n                },\n                \"file\": {\n                  \"description\": \"The file in what was downloaded, relative to it, `/` between the names, without `..` (`language-servers.invalid-program`): the program, or what `runner` runs.\",\n                  \"type\": \"string\"\n                },\n                \"runner\": {\n                  \"description\": \"The program that runs `file`, as `server-command.program` with the place `system`, such as `node` for a server in JavaScript; it needs the permission `processes` too. Absent: `file` is the program.\",\n                  \"type\": \"string\"\n                },\n                \"arguments\": {\n                  \"description\": \"After `file`.\",\n                  \"type\": \"array\",\n                  \"items\": {\n                    \"type\": \"string\"\n                  }\n                }\n              },\n              \"required\": [\n                \"url\",\n                \"sha512\",\n                \"content\",\n                \"file\"\n              ],\n              \"additionalProperties\": false\n            }\n          },\n          \"required\": [\n            \"download\"\n          ],\n          \"additionalProperties\": false\n        }\n      ]\n    },\n    \"initialization\": {\n      \"description\": \"`initializationOptions` of the request `initialize`: JSON, the text of an object. In the contract JSON is text.\",\n      \"type\": \"string\"\n    },\n    \"settings\": {\n      \"description\": \"What the server gets for `workspace/configuration` and `workspace/didChangeConfiguration`: JSON, the text of an object whose keys are the sections, such as `{\\\"json\\\": {\\\"schemas\\\": []}}`.\",\n      \"type\": \"string\"\n    },\n    \"features\": {\n      \"description\": \"What the core may ask it, see `language-provider.features`: the client asks only what the server says it can.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"description\": \"What a provider can be asked, a function of `language-handler` each.\\n\\n`completion`: `complete` and `resolve-completion`\\n\\n`signatures`: `signatures`\\n\\n`declaration`: `locate` with `declaration`\\n\\n`implementation`: `locate` with `implementation`\\n\\n`type-definition`: `locate` with `type-definition`\\n\\n`usages`: `locate` with `usages`\\n\\n`rename`: `prepare-rename` and `rename`\\n\\n`code-actions`: `code-actions` and `resolve-code-action`\\n\\n`formatting`: `format`\\n\\n`document-symbols`: `document-symbols`\\n\\n`line-marks`: `line-marks`. A provider with it has `implementation` too: a click on a mark of what is below asks `locate` with `implementation`.\\n\\n`document-highlights`: The uses of a name in its document. Built-in plugins only, in a `language-server` too: the client of the servers asks every server that knows them.\\n\\n`completion-stops`: The places that a completion leaves to fill in. Built-in plugins only, as `document-highlights`.\\n\\n`inlay-hints`: The names of parameters and the types that the editor may show between the words. Built-in plugins only, as `document-highlights`.\\n\\n`call-hierarchy`: Who calls a function and whom it calls. Built-in plugins only, as `document-highlights`.\\n\\n`type-hierarchy`: What a type inherits from and what inherits from it. Built-in plugins only, as `document-highlights`.\\n\\n`code-action-previews`: What an action of `code-actions` would change, before it is chosen. Built-in plugins only, as `document-highlights`.\\n\\n`members`: The members of the types of a document, also the inherited ones. Built-in plugins only, as `document-highlights`.\\n\\n`source-definitions`: The code behind a name whose declaration has none. Built-in plugins only, as `document-highlights`.\",\n        \"type\": \"string\",\n        \"enum\": [\n          \"completion\",\n          \"hover\",\n          \"signatures\",\n          \"declaration\",\n          \"implementation\",\n          \"type-definition\",\n          \"usages\",\n          \"rename\",\n          \"code-actions\",\n          \"formatting\",\n          \"document-symbols\",\n          \"line-marks\",\n          \"document-highlights\",\n          \"completion-stops\",\n          \"inlay-hints\",\n          \"call-hierarchy\",\n          \"type-hierarchy\",\n          \"code-action-previews\",\n          \"members\",\n          \"source-definitions\"\n        ]\n      }\n    },\n    \"completion-triggers\": {\n      \"description\": \"See `language-provider.completion-triggers`.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\"\n      }\n    },\n    \"signature-triggers\": {\n      \"description\": \"See `language-provider.signature-triggers`.\",\n      \"type\": \"array\",\n      \"items\": {\n        \"type\": \"string\"\n      }\n    }\n  },\n  \"required\": [\n    \"id\",\n    \"title-key\",\n    \"program\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "decoration-source",
        kind: Kind::Contribution,
        summary: "Extension point \"decoration sources\": how a plugin marks the text in the editor beyond diagnostics, such as the lines a test covers or a value next to its name.",
        text: "Extension point \"decoration sources\": how a plugin marks the text in the editor beyond diagnostics, such as the lines a test covers or a value next to its name. The plugin gives the decorations of a file as data; the core draws them, in the colors of the roles of the current theme, so both themes keep their contrast. Open to third-party plugins.",
        script: "",
        table: Some(Table {
            name: "decoration-source",
            schema: "{\n  \"type\": \"object\",\n  \"properties\": {\n    \"id\": {\n      \"description\": \"The id of the contribution: the id of the plugin, a dot and a name of lowercase letters, digits and single dashes, such as `acme.hello.greet`; unique in the plugin.\",\n      \"type\": \"string\"\n    }\n  },\n  \"required\": [\n    \"id\"\n  ],\n  \"additionalProperties\": false\n}",
        }),
        functions: &[],
        types: &[],
    },
    Point {
        name: "command-handler",
        kind: Kind::Handler,
        summary: "What a plugin with commands implements.",
        text: "What a plugin with commands implements.",
        script: "commandHandler",
        table: None,
        functions: &[Function {
            qualified: "command-handler.run",
            script: "run",
            text: "Runs a command of this plugin. The core has checked the arguments against the parameters. The limit is 5 s.",
            declaration: "run(command: string, args: readonly Argument[]): Promise<void> | void;",
            is_async: true,
            throws: false,
        }],
        types: &[
            Declaration {
                name: "Argument",
                declaration: "export interface Argument {\n  name: string;\n  value: Value;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "Value",
                declaration: "/** The value of a setting or of a command argument. */\nexport type Value =\n  | { tag: \"boolean\"; val: boolean }\n  | { tag: \"integer\"; val: number }\n  | { tag: \"number\"; val: number }\n  | { tag: \"text\"; val: string }\n  | { tag: \"texts\"; val: string[] };",
            },
        ],
    },
    Point {
        name: "settings-handler",
        kind: Kind::Handler,
        summary: "What a plugin that reacts to changes of its settings implements.",
        text: "What a plugin that reacts to changes of its settings implements.",
        script: "settingsHandler",
        table: None,
        functions: &[Function {
            qualified: "settings-handler.changed",
            script: "changed",
            text: "Event: the value of a setting of this plugin changed. The limit is 50 ms. A third-party plugin that is woken and not loaded yet gets the last value of each setting that changed meanwhile once it is loaded; one that sleeps is not told and reads its settings when it wakes.",
            declaration: "changed(key: string, value: Value): Promise<void> | void;",
            is_async: true,
            throws: false,
        }],
        types: &[
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "Value",
                declaration: "/** The value of a setting or of a command argument. */\nexport type Value =\n  | { tag: \"boolean\"; val: boolean }\n  | { tag: \"integer\"; val: number }\n  | { tag: \"number\"; val: number }\n  | { tag: \"text\"; val: string }\n  | { tag: \"texts\"; val: string[] };",
            },
        ],
    },
    Point {
        name: "tool-window-handler",
        kind: Kind::Handler,
        summary: "What a plugin with tool windows implements.",
        text: "What a plugin with tool windows implements. The core calls the function of the content kind of the window, the key `content` of its `[[tool-window]]` in `plugin.toml`; a plugin answers the other ones with an error. A plugin whose windows are all `native` needs none.\n\n- `content = \"tree\"`: `tree-children`, a level at a time.\n- `content = \"list\"`: `list-items`.\n- `content = \"text\"`: `text`.\n- `content = { table = { columns = [{ id = \"name\", title-key = \"columns.name\", kind = \"text\" }, { id = \"size\", title-key = \"columns.size\", kind = \"number\", sortable = true }] } }`: `table-rows`, whose rows have a cell for each column in the order of `columns`, of the kind of the column: `{ tag: \"label\", val: … }` for `text`, `{ tag: \"number\", val: … }`, `{ tag: \"check\", val: … }`, `{ tag: \"icon\", val: … }`.\n- `content = \"form\"`: `form`.\n\nEach kind may get `event`: what the person did in the window.",
        script: "toolWindowHandler",
        table: None,
        functions: &[
            Function {
                qualified: "tool-window-handler.tree-children",
                script: "treeChildren",
                text: "The children of a tree node in the order they are shown; without `parent` the top level. The limit is 5 s.",
                declaration: "treeChildren?(window: string, parent: string | undefined): Promise<TreeNode[]> | TreeNode[];",
                is_async: true,
                throws: false,
            },
            Function {
                qualified: "tool-window-handler.list-items",
                script: "listItems",
                text: "The items of a list in the order they are shown. The limit is 5 s.",
                declaration: "listItems?(window: string): Promise<ListItem[]> | ListItem[];",
                is_async: true,
                throws: false,
            },
            Function {
                qualified: "tool-window-handler.text",
                script: "text",
                text: "The text of the window; 100 000 lines are shown, and 5000 characters of a line. The limit is 5 s.",
                declaration: "text?(window: string): Promise<string> | string;",
                is_async: true,
                throws: false,
            },
            Function {
                qualified: "tool-window-handler.table-rows",
                script: "tableRows",
                text: "At most `count` rows of a table from the row `first` on, counted from zero, in the order of `sort`, absent: the plugin's own. The core asks for the pages around the rows in sight, again after `refresh` and when the user sorts, and drops answers for an order that is not the current one. The limit is 5 s. Added in 0.4.",
                declaration: "tableRows?(window: string, sort: TableSort | undefined, first: number, count: number): Promise<TablePage> | TablePage;",
                is_async: true,
                throws: false,
            },
            Function {
                qualified: "tool-window-handler.form",
                script: "form",
                text: "The fields of a form, with their values. The core asks when the window is shown and after `refresh`; what the user typed meanwhile stays where the field is the same. The limit is 5 s. Added in 0.4.",
                declaration: "form?(window: string): Promise<FormContent> | FormContent;",
                is_async: true,
                throws: false,
            },
            Function {
                qualified: "tool-window-handler.event",
                script: "event",
                text: "Event: the user did something in the window. The limit is 50 ms: start a command for anything longer.",
                declaration: "event?(window: string, event: ToolWindowEvent): Promise<void> | void;",
                is_async: true,
                throws: false,
            },
        ],
        types: &[
            Declaration {
                name: "ActionIcon",
                declaration: "/** What a tool window or a button is for. */\nexport type ActionIcon = \"project\" | \"structure\" | \"problems\" | \"find\" | \"search\" | \"settings\" | \"refresh\" | \"expand-all\" | \"collapse-all\" | \"previous\" | \"next\" | \"close\" | \"run\" | \"stop\" | \"branch\" | \"tag\" | \"stash\" | \"package\" | \"script\" | \"terminal\" | \"commit\" | \"history\" | \"plugin\" | \"sleeping\" | \"disabled\" | \"locked\" | \"draft\" | \"frozen\" | \"add\" | \"locate\";",
            },
            Declaration {
                name: "CellIcon",
                declaration: "/** An icon in a cell and what it means: the tooltip of the icon and what a screen reader says. */\nexport interface CellIcon {\n  icon: Icon;\n  label: Label;\n}",
            },
            Declaration {
                name: "CheckChange",
                declaration: "/** A check box that the user checked or cleared. */\nexport interface CheckChange {\n  /** The id of the tree node, the list item or the row. */\n  element: string;\n  /** The id of the column of a table; absent for a tree or a list. */\n  cell?: string;\n  checked: boolean;\n}",
            },
            Declaration {
                name: "ChoiceField",
                declaration: "export interface ChoiceField {\n  /** The value of a choice; absent: none is chosen yet. */\n  value?: string;\n  choices: FieldChoice[];\n}",
            },
            Declaration {
                name: "FieldChoice",
                declaration: "export interface FieldChoice {\n  value: string;\n  label: Label;\n}",
            },
            Declaration {
                name: "FieldKind",
                declaration: "/** A field and its value. */\nexport type FieldKind =\n  | { tag: \"text\"; val: TextField }\n  | { tag: \"number\"; val: NumberField }\n  /** A check box, checked or not. */\n  | { tag: \"check\"; val: boolean }\n  | { tag: \"choice\"; val: ChoiceField };",
            },
            Declaration {
                name: "FormContent",
                declaration: "/**\n * Fields that the user fills and a button that runs a command of the plugin with them. The core\n * checks what is required, the numbers and their limits while the user types, and calls the plugin only\n * for the button.\n */\nexport interface FormContent {\n  /** The ids unique in the form (`tool-windows.invalid-form`). At most 100 fields, with at most 1000 choices each. */\n  fields: FormField[];\n  submit: FormSubmit;\n}",
            },
            Declaration {
                name: "FormField",
                declaration: "export interface FormField {\n  /** Unique in the form: the name of the argument of the command. */\n  id: string;\n  /** Key of the label in the string resources. */\n  labelKey: string;\n  /** Key of the text under the field. */\n  descriptionKey?: string;\n  /** The button is inactive while the field is empty. */\n  required: boolean;\n  kind: FieldKind;\n  /**\n   * Why the plugin did not take the value, shown under the field in the color of errors: it gives it with\n   * the answer to `form` after the command, which calls `refresh`.\n   */\n  error?: Label;\n}",
            },
            Declaration {
                name: "FormSubmit",
                declaration: "export interface FormSubmit {\n  /** Key of the title of the button. */\n  titleKey: string;\n  /**\n   * A command of the plugin with a parameter for each field, named by its id: `text` for a text and a\n   * choice, `number` or `integer` for a number, `boolean` for a check box. The button runs it with the\n   * values, an empty field without its argument. The core checks the arguments as for any command.\n   */\n  command: string;\n}",
            },
            Declaration {
                name: "Icon",
                declaration: "/** What an icon stands for. Which picture it is, the core decides. */\nexport type Icon =\n  /** The type of a file. The payload is its name or its path. */\n  | { tag: \"file\"; val: string }\n  | { tag: \"directory\" }\n  | { tag: \"symbol\"; val: SymbolKind }\n  | { tag: \"severity\"; val: Severity }\n  | { tag: \"action\"; val: ActionIcon }\n  /**\n   * A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host\n   * reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of\n   * shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no\n   * second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.\n   * Added in 0.4.3.\n   */\n  | { tag: \"picture\"; val: string };",
            },
            Declaration {
                name: "Label",
                declaration: "/** What a node of a tree, an item of a list, a cell of a table or a choice says. */\nexport type Label =\n  /**\n   * A text of the string resources of the plugin, such as an action or a note: \"No package.json in the\n   * project\", \"Checkout\".\n   */\n  | { tag: \"message\"; val: Message }\n  /**\n   * Data shown as it is, such as the name of a file or of a branch. Of more than 500 UTF-16 code units a\n   * part is shown.\n   */\n  | { tag: \"data\"; val: string };",
            },
            Declaration {
                name: "ListItem",
                declaration: "export interface ListItem {\n  /** Unique in the window and stable, see `tree-node.id`. */\n  id: string;\n  /** See `tree-node.label`. */\n  label: Label;\n  matches: Span[];\n  detail?: string;\n  icon?: Icon;\n  /** See `tree-node.check`. */\n  check?: boolean;\n}",
            },
            Declaration {
                name: "Message",
                declaration: "/**\n * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the\n * argument `name`. The values are data, such as the name of a file or a version: they are shown as\n * they are.\n */\nexport interface Message {\n  key: string;\n  arguments: MessageArgument[];\n}",
            },
            Declaration {
                name: "MessageArgument",
                declaration: "export interface MessageArgument {\n  name: string;\n  value: string;\n}",
            },
            Declaration {
                name: "NumberField",
                declaration: "export interface NumberField {\n  value?: number;\n  min?: number;\n  max?: number;\n  /** Only whole numbers. */\n  integer: boolean;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "Severity",
                declaration: "export type Severity = \"error\" | \"warning\" | \"information\" | \"hint\";",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "Span",
                declaration: "/**\n * A part of a text of one line, such as a label: UTF-16 code units from the start of it, up to and\n * not including `end`.\n */\nexport interface Span {\n  start: number;\n  end: number;\n}",
            },
            Declaration {
                name: "SymbolKind",
                declaration: "/** What a name stands for. It decides the icon. */\nexport type SymbolKind = \"file\" | \"directory\" | \"module\" | \"class\" | \"interface\" | \"type-alias\" | \"enum\" | \"enum-member\" | \"function\" | \"method\" | \"constructor\" | \"property\" | \"variable\" | \"constant\" | \"type-parameter\" | \"keyword\" | \"text\";",
            },
            Declaration {
                name: "TableCell",
                declaration: "export type TableCell =\n  | { tag: \"label\"; val: Label }\n  /** Written by the core in the language of the interface. */\n  | { tag: \"number\"; val: number }\n  | { tag: \"check\"; val: boolean }\n  /** See `cell-kind.icon`. */\n  | { tag: \"icon\"; val: CellIcon };",
            },
            Declaration {
                name: "TablePage",
                declaration: "/** Some rows of a table: the ones from `first` on, at most the number that was asked for. */\nexport interface TablePage {\n  /** How many rows the table has, in all. */\n  total: number;\n  /** The index of the first of `rows`, from zero. */\n  first: number;\n  rows: TableRow[];\n}",
            },
            Declaration {
                name: "TableRow",
                declaration: "export interface TableRow {\n  /** Unique in the table and stable, see `tree-node.id`: the selection and the events name it. */\n  id: string;\n  /** One for each column, in the order of the columns. */\n  cells: TableCell[];\n}",
            },
            Declaration {
                name: "TableSort",
                declaration: "/** The order the user chose. */\nexport interface TableSort {\n  /** The id of a sortable column. */\n  by: string;\n  descending: boolean;\n}",
            },
            Declaration {
                name: "TextField",
                declaration: "export interface TextField {\n  value: string;\n  /** Key of the text in the empty field. */\n  placeholderKey?: string;\n}",
            },
            Declaration {
                name: "ToolWindowEvent",
                declaration: "/** What the user did in the window. The payload is the id of a tree node or a list item. */\nexport type ToolWindowEvent =\n  /** Expanded a tree node. A notification only: the core asks for the children itself. */\n  | { tag: \"expanded\"; val: string }\n  /** Moved the selection to an element. */\n  | { tag: \"selected\"; val: string }\n  /** Pressed Enter on an element or double-clicked it. */\n  | { tag: \"activated\"; val: string }\n  /** Checked or cleared a check box. Added in 0.4. */\n  | { tag: \"checked\"; val: CheckChange };",
            },
            Declaration {
                name: "TreeNode",
                declaration: "export interface TreeNode {\n  /**\n   * Unique in the window and stable: after `refresh` the core finds the expanded and the\n   * selected nodes by their ids.\n   */\n  id: string;\n  /** Of more than 500 UTF-16 code units a part is shown, with the first match in it. */\n  label: Label;\n  /** The parts of the label that stand out, in order: in the text that is shown. */\n  matches: Span[];\n  /** Shown after the label: a path, a count, a signature. */\n  detail?: string;\n  icon?: Icon;\n  /** The node may have children. The core asks for them when the user expands the node. */\n  expandable: boolean;\n  /**\n   * The node is shown expanded until the user collapses it. In a window of a third-party plugin some 500 nodes open\n   * by themselves; the others the user expands.\n   */\n  expanded: boolean;\n  /** Something is going on, such as a script that runs: the core shows that it is. */\n  busy: boolean;\n  /**\n   * The file or the directory the node stands for, see `documents`: the core shows its status\n   * (`vcs`). A directory that it does not name, such as a group of results, has none.\n   */\n  path?: string;\n  /**\n   * A check box before the label, checked or not; absent: none. The user checks it at once, and the plugin\n   * is told (`tool-window-event.checked`). Added in 0.4.\n   */\n  check?: boolean;\n}",
            },
        ],
    },
    Point {
        name: "document-handler",
        kind: Kind::Handler,
        summary: "What a plugin with a `document-listener` implements.",
        text: "What a plugin with a `document-listener` implements.",
        script: "documentHandler",
        table: None,
        functions: &[Function {
            qualified: "document-handler.event",
            script: "event",
            text: "Event: something happened to a document in one of the languages of the listener. The limit is 50 ms. The documents that are open when the plugin is registered are in `documents.open-documents`.",
            declaration: "event(event: DocumentEvent): Promise<void> | void;",
            is_async: true,
            throws: false,
        }],
        types: &[
            Declaration {
                name: "ActiveEditor",
                declaration: "/** Where the user is. */\nexport interface ActiveEditor {\n  path: string;\n  version: number;\n  /** Empty when nothing is selected. */\n  selection: Range;\n  /** The end of the selection that moves. */\n  caret: Position;\n}",
            },
            Declaration {
                name: "Document",
                declaration: "/** An open file. */\nexport interface Document {\n  path: string;\n  language: string;\n  /**\n   * Grows with every change of the text. A path never gets the same version twice while the\n   * application runs, also when the file is closed and opened again.\n   */\n  version: number;\n  /** How the file is indented: what `.editorconfig` and the settings say. */\n  indentation: Indentation;\n}",
            },
            Declaration {
                name: "DocumentChange",
                declaration: "/**\n * The change of a text from one version to another. Changes are joined while the plugin handles an\n * earlier event, so the versions may be more than one apart.\n *\n * A plugin with a copy of the text compares the versions. `version` not newer than its copy: it has\n * the change already, because `text` gave it. `previous-version` other than the one of its copy: it\n * missed something and takes the text anew.\n */\nexport interface DocumentChange {\n  path: string;\n  previousVersion: number;\n  version: number;\n  /**\n   * One after another: each range is in the text that the edits before it left. Absent when there\n   * are too many of them: take the text with `text`.\n   */\n  edits?: TextEdit[];\n}",
            },
            Declaration {
                name: "DocumentEvent",
                declaration: "/**\n * Something that happened to an open document, see `document-handler.event`.\n *\n * When its file gets another name on the disk, the document is closed and opened with that name; when\n * the file is deleted, the document stays open, with changes that are not saved.\n */\nexport type DocumentEvent =\n  /** It is open now. `text` gives its text. */\n  | { tag: \"opened\"; val: Document }\n  | { tag: \"changed\"; val: DocumentChange }\n  /** It is indented in another way now. The text is the same. */\n  | { tag: \"indentation-changed\"; val: Document }\n  /** Its text is on the disk now. */\n  | { tag: \"saved\"; val: Document }\n  /** The payload is the path. */\n  | { tag: \"closed\"; val: string }\n  /**\n   * Some events did not reach the plugin: too many were waiting, a handler did not end in time, or the plugin\n   * was being loaded — an event waits for a third-party plugin that it wakes no longer than 40 ms. What is open\n   * is in `open-documents`, the texts are in `text`.\n   */\n  | { tag: \"lost\" }\n  /**\n   * The caret or the selection of the editor that has the focus moved, or another editor got the focus:\n   * for a listener with `selections`. While the plugin handles an earlier event, these are joined: the last\n   * one stays. Added in 0.4.\n   */\n  | { tag: \"selection-changed\"; val: ActiveEditor };",
            },
            Declaration {
                name: "Indentation",
                declaration: "export interface Indentation {\n  /** Columns. */\n  size: number;\n  tabs: boolean;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "Range",
                declaration: "/** From `start` up to and not including `end`, which is not before `start`. */\nexport interface Range {\n  start: Position;\n  end: Position;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "TextEdit",
                declaration: "/**\n * A replacement of a range; an empty range is an insertion, an empty text a deletion. Where the core\n * makes an edit, the line breaks of the new text, whatever they are, become the ones of the file.\n */\nexport interface TextEdit {\n  range: Range;\n  newText: string;\n}",
            },
        ],
    },
    Point {
        name: "project-handler",
        kind: Kind::Handler,
        summary: "What a plugin with a `project-listener` implements.",
        text: "What a plugin with a `project-listener` implements.",
        script: "projectHandler",
        table: None,
        functions: &[Function {
            qualified: "project-handler.event",
            script: "event",
            text: "Event: something happened to the project. The limit is 50 ms.",
            declaration: "event(event: ProjectEvent): Promise<void> | void;",
            is_async: true,
            throws: false,
        }],
        types: &[
            Declaration {
                name: "ChangeKind",
                declaration: "export type ChangeKind = \"created\" | \"changed\" | \"deleted\";",
            },
            Declaration {
                name: "EndedProgram",
                declaration: "export type EndedProgram =\n  /** The number that `processes.start` gave. */\n  | { tag: \"process\"; val: number }\n  /** The number that `terminals.run` gave. */\n  | { tag: \"run\"; val: number };",
            },
            Declaration {
                name: "FileChange",
                declaration: "export interface FileChange {\n  path: string;\n  kind: ChangeKind;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "ProgramEnd",
                declaration: "/** A program that is gone. */\nexport interface ProgramEnd {\n  program: EndedProgram;\n  /** The exit code; absent when it was killed. */\n  code?: number;\n}",
            },
            Declaration {
                name: "ProjectEvent",
                declaration: "/** Something that happened to the project, see `project-handler.event`. */\nexport type ProjectEvent =\n  /** Whether the project is trusted now. */\n  | { tag: \"trust-changed\"; val: boolean }\n  /**\n   * Files and directories changed on the disk, whoever changed them. What is inside `.git` is left\n   * out. The plugin may have seen some of it already.\n   */\n  | { tag: \"files-changed\"; val: FileChange[] }\n  /**\n   * Too much changed to list it, or some events did not reach the plugin, also while a third-party plugin\n   * that is woken was being loaded: look again at these files and directories, at the directories with\n   * everything in them. Empty means the whole project, and `is-trusted` too.\n   */\n  | { tag: \"rescan\"; val: string[] }\n  /**\n   * A program that this third-party plugin started is gone, for whatever reason: it ended, it was killed, a person took\n   * back its permission or the trust of the project. Only the plugin that started it hears it, whatever\n   * `project-listener.file-changes` says, so nobody has to wait in `processes.read` or `terminals.wait` for longer than\n   * a command may. What a process wrote last may still be there to read. Of a program that ends at once it may come\n   * before the call that started it has given the number. Added in 0.4.3.\n   */\n  | { tag: \"program-ended\"; val: ProgramEnd };",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "language-handler",
        kind: Kind::Handler,
        summary: "What a plugin with a `language-provider` implements: the functions of the features of its providers; it answers the other ones with an error.",
        text: "What a plugin with a `language-provider` implements: the functions of the features of its providers; it answers the other ones with an error. `provider` is the id of the contribution.\n\nThe limit is 5 s for what is asked while the user types (`complete`, `resolve-completion`, `hover`, `signatures`, `document-symbols`) and 30 s for the rest: where the user asked and waits, and the marks of the lines, which are asked after a pause.",
        script: "languageHandler",
        table: None,
        functions: &[
            Function {
                qualified: "language-handler.code-actions",
                script: "codeActions",
                text: "What can be done about the range; `kind` limits it to one kind.",
                declaration: "codeActions?(provider: string, document: Document, range: Range, kind: CodeActionKind | undefined): Promise<CodeAction[]> | CodeAction[];",
                is_async: true,
                throws: false,
            },
            Function {
                qualified: "language-handler.resolve-code-action",
                script: "resolveCodeAction",
                text: "The edits of an action of the last answer to `code-actions`. The core applies them. Empty if the provider did it all with `documents.apply`.",
                declaration: "resolveCodeAction?(provider: string, document: Document, data: string): Promise<DocumentEdits[]> | DocumentEdits[];",
                is_async: true,
                throws: false,
            },
        ],
        types: &[
            Declaration {
                name: "CodeAction",
                declaration: "export interface CodeAction {\n  /** In the language of the provider. */\n  title: string;\n  kind: CodeActionKind;\n  /** The one that is suggested for the problem. */\n  preferred: boolean;\n  /** Of the provider, for `resolve-code-action`. */\n  data: string;\n}",
            },
            Declaration {
                name: "CodeActionKind",
                declaration: "export type CodeActionKind = \"quick-fix\" | \"refactoring\" | \"organize-imports\" | \"source\";",
            },
            Declaration {
                name: "Document",
                declaration: "/** An open file. */\nexport interface Document {\n  path: string;\n  language: string;\n  /**\n   * Grows with every change of the text. A path never gets the same version twice while the\n   * application runs, also when the file is closed and opened again.\n   */\n  version: number;\n  /** How the file is indented: what `.editorconfig` and the settings say. */\n  indentation: Indentation;\n}",
            },
            Declaration {
                name: "DocumentEdits",
                declaration: "/**\n * The edits of one file. All ranges are in the same text, the one before the edits; the edits do not\n * overlap. Insertions at the same position are made in the order of the list, and before a replacement\n * that starts there.\n */\nexport interface DocumentEdits {\n  path: string;\n  /**\n   * The version of the open document the ranges belong to: if it is another one by now or the file is\n   * not open any more, the edits are refused (`documents.stale`). Absent when they belong to the text\n   * on the disk: if the file is open and has changes that are not saved, the edits are refused too.\n   */\n  version?: number;\n  edits: TextEdit[];\n}",
            },
            Declaration {
                name: "Indentation",
                declaration: "export interface Indentation {\n  /** Columns. */\n  size: number;\n  tabs: boolean;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "Range",
                declaration: "/** From `start` up to and not including `end`, which is not before `start`. */\nexport interface Range {\n  start: Position;\n  end: Position;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "TextEdit",
                declaration: "/**\n * A replacement of a range; an empty range is an insertion, an empty text a deletion. Where the core\n * makes an edit, the line breaks of the new text, whatever they are, become the ones of the file.\n */\nexport interface TextEdit {\n  range: Range;\n  newText: string;\n}",
            },
        ],
    },
    Point {
        name: "search-handler",
        kind: Kind::Handler,
        summary: "What a plugin with search sources implements.",
        text: "What a plugin with search sources implements.",
        script: "searchHandler",
        table: None,
        functions: &[Function {
            qualified: "search-handler.search",
            script: "search",
            text: "Looks for the query and adds the results with `search.add` as it finds them. Ends when there are no more. A search that is not needed any more is cancelled: the future is dropped at its next `await` and `search.add` answers no. The limit is 60 s.",
            declaration: "search(source: string, query: SearchQuery): Promise<void> | void;",
            is_async: true,
            throws: false,
        }],
        types: &[
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SearchOptions",
                declaration: "/** For the kind `text`; the other ones match the way they think best. */\nexport interface SearchOptions {\n  /** Only inside of this directory, see `documents`. Absent means the whole project. */\n  directory?: string;\n  matchCase: boolean;\n  wholeWord: boolean;\n  regularExpression: boolean;\n  /**\n   * Masks of file names, such as `*.ts`; one that starts with `!` leaves files out. Empty means\n   * every file.\n   */\n  files: string[];\n}",
            },
            Declaration {
                name: "SearchQuery",
                declaration: "export interface SearchQuery {\n  /** For `search.add`. */\n  run: number;\n  /** What the user typed. Not empty; only for the kind `text` it may be nothing but spaces. */\n  text: string;\n  /**\n   * How many results are needed. Of more than that the ones that were added first are kept: a source\n   * whose results differ in rank adds the best ones first.\n   */\n  limit: number;\n  options: SearchOptions;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "pick-list-handler",
        kind: Kind::Handler,
        summary: "What a plugin with a `pick-list` implements.",
        text: "What a plugin with a `pick-list` implements.",
        script: "pickListHandler",
        table: None,
        functions: &[Function {
            qualified: "pick-list-handler.items",
            script: "items",
            text: "The items of a list in the order they are shown; of more than 10 000 the first ones are kept. The limit is 5 s.",
            declaration: "items(list: string, context: string | undefined): Promise<PickItem[]> | PickItem[];",
            is_async: true,
            throws: false,
        }],
        types: &[
            Declaration {
                name: "ActionIcon",
                declaration: "/** What a tool window or a button is for. */\nexport type ActionIcon = \"project\" | \"structure\" | \"problems\" | \"find\" | \"search\" | \"settings\" | \"refresh\" | \"expand-all\" | \"collapse-all\" | \"previous\" | \"next\" | \"close\" | \"run\" | \"stop\" | \"branch\" | \"tag\" | \"stash\" | \"package\" | \"script\" | \"terminal\" | \"commit\" | \"history\" | \"plugin\" | \"sleeping\" | \"disabled\" | \"locked\" | \"draft\" | \"frozen\" | \"add\" | \"locate\";",
            },
            Declaration {
                name: "Argument",
                declaration: "export interface Argument {\n  name: string;\n  value: Value;\n}",
            },
            Declaration {
                name: "CommandTarget",
                declaration: "export interface CommandTarget {\n  /** The id of the command. */\n  command: string;\n  arguments: Argument[];\n}",
            },
            Declaration {
                name: "Icon",
                declaration: "/** What an icon stands for. Which picture it is, the core decides. */\nexport type Icon =\n  /** The type of a file. The payload is its name or its path. */\n  | { tag: \"file\"; val: string }\n  | { tag: \"directory\" }\n  | { tag: \"symbol\"; val: SymbolKind }\n  | { tag: \"severity\"; val: Severity }\n  | { tag: \"action\"; val: ActionIcon }\n  /**\n   * A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host\n   * reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of\n   * shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no\n   * second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.\n   * Added in 0.4.3.\n   */\n  | { tag: \"picture\"; val: string };",
            },
            Declaration {
                name: "Label",
                declaration: "/** What a node of a tree, an item of a list, a cell of a table or a choice says. */\nexport type Label =\n  /**\n   * A text of the string resources of the plugin, such as an action or a note: \"No package.json in the\n   * project\", \"Checkout\".\n   */\n  | { tag: \"message\"; val: Message }\n  /**\n   * Data shown as it is, such as the name of a file or of a branch. Of more than 500 UTF-16 code units a\n   * part is shown.\n   */\n  | { tag: \"data\"; val: string };",
            },
            Declaration {
                name: "Message",
                declaration: "/**\n * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the\n * argument `name`. The values are data, such as the name of a file or a version: they are shown as\n * they are.\n */\nexport interface Message {\n  key: string;\n  arguments: MessageArgument[];\n}",
            },
            Declaration {
                name: "MessageArgument",
                declaration: "export interface MessageArgument {\n  name: string;\n  value: string;\n}",
            },
            Declaration {
                name: "PickItem",
                declaration: "export interface PickItem {\n  /**\n   * What the item says: an action is a text of the string resources, a branch is data. Of more than 500\n   * UTF-16 code units of data a part is shown.\n   */\n  label: Label;\n  /** Shown after the label, such as the upstream of a branch; data, shown as it is. */\n  detail?: string;\n  icon?: Icon;\n  /**\n   * Key of the title of the group of the item in the string resources, such as \"Local\" and \"Remote\".\n   * The items of a group are together, the groups in the order of their first items.\n   */\n  groupKey?: string;\n  /** Shown above the others whatever the user types, such as \"New Branch…\". */\n  pinned: boolean;\n  /**\n   * Run when the user chooses the item; the list is closed then. The command may show another list,\n   * such as the actions of a branch.\n   */\n  command: CommandTarget;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "Severity",
                declaration: "export type Severity = \"error\" | \"warning\" | \"information\" | \"hint\";",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "SymbolKind",
                declaration: "/** What a name stands for. It decides the icon. */\nexport type SymbolKind = \"file\" | \"directory\" | \"module\" | \"class\" | \"interface\" | \"type-alias\" | \"enum\" | \"enum-member\" | \"function\" | \"method\" | \"constructor\" | \"property\" | \"variable\" | \"constant\" | \"type-parameter\" | \"keyword\" | \"text\";",
            },
            Declaration {
                name: "Value",
                declaration: "/** The value of a setting or of a command argument. */\nexport type Value =\n  | { tag: \"boolean\"; val: boolean }\n  | { tag: \"integer\"; val: number }\n  | { tag: \"number\"; val: number }\n  | { tag: \"text\"; val: string }\n  | { tag: \"texts\"; val: string[] };",
            },
        ],
    },
    Point {
        name: "documents",
        kind: Kind::Service,
        summary: "The files that are open in the editor and the texts of files.",
        text: "The files that are open in the editor and the texts of files.\n\nA path here and everywhere else in the API names a file: relative to the root of the project, with `/` between the names and without `.` and `..`, or, for a file outside of the project, absolute, as the system writes it. A plugin may pass the absolute path of a file of the project too, also through a symbolic link to the root; the core always gives the relative one.\n\nThe language of a document is one of `typescript`, `typescriptreact`, `javascript`, `javascriptreact`, `json`, `jsonc`, `css`, `scss`, `html`, `markdown` and `plaintext`, which is everything else, or the id of a language that a plugin contributes (`languages.language`).\n\nA third-party plugin reads the documents and the texts of the files it may read, and changes the ones it may change (`permissions.files`), by their real paths. The list of open documents and the events of a listener are only about the files it may read.",
        script: "documents",
        table: None,
        functions: &[
            Function {
                qualified: "documents.open-documents",
                script: "openDocuments",
                text: "The documents that are open in the editor, each once whatever the number of its tabs. From memory.",
                declaration: "openDocuments(): Document[];",
                is_async: false,
                throws: false,
            },
            Function {
                qualified: "documents.active",
                script: "active",
                text: "The editor that has the focus, or had it last.",
                declaration: "active(): ActiveEditor | undefined;",
                is_async: false,
                throws: false,
            },
            Function {
                qualified: "documents.language-of",
                script: "languageOf",
                text: "The language of a file by its name, open or not: the built-in languages first, then the ones of the plugins (`languages.language`); `plaintext` for anything else. From memory. Added in 0.4: a plugin does not keep a copy of the table.",
                declaration: "languageOf(path: string): string;",
                is_async: false,
                throws: false,
            },
            Function {
                qualified: "documents.text",
                script: "text",
                text: "The current text of an open document, with changes that are not saved; absent if it is not open. It is never older than the last event that the plugin got about the document. Its line breaks may be other ones than the file has; positions are the same. A byte order mark is not a part of a text.",
                declaration: "text(path: string): DocumentText | undefined;",
                is_async: false,
                throws: false,
            },
            Function {
                qualified: "documents.read",
                script: "read",
                text: "The text of any file: the current one of an open document, otherwise the one on the disk. Files that are not text (`documents.not-text`) or too big (`documents.too-big`) are refused. Edits of an open document are made for what `text` gives: it has the version too.",
                declaration: "read(path: string): Promise<string>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "documents.apply",
                script: "apply",
                text: "Changes several files at once, each of them listed once: all of them or, after an error, none. An open document is changed like by typing and stays unsaved; a file that is not open is changed on the disk. Returns when it is done: `text` and `read` give the new texts. It goes on when the call is dropped.\n\nThe change is one step of undo. Taking it back in one file takes it back in the other ones whose text is still the one that the change left; the rest stays as it is, and the user is told.\n\nWhile the user composes a character with an input method, the editor cannot be changed (`documents.busy`).",
                declaration: "apply(edits: readonly DocumentEdits[]): Promise<void>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "documents.save",
                script: "save",
                text: "Saves the open documents of these files that have changes that are not saved, as Save does: formatted first when the user wants it. Returns when they are written, so that a program that reads the files next, such as git for a commit, reads what the user sees. A file that is not open or has nothing to save is nothing to do. A document that is not written — the file changed on the disk meanwhile, the system refused the write — is `documents.not-saved` with its path; the others are written anyway. It goes on when the call is dropped. Added in 0.3.0.",
                declaration: "save(paths: readonly string[]): Promise<void>;",
                is_async: true,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "ActiveEditor",
                declaration: "/** Where the user is. */\nexport interface ActiveEditor {\n  path: string;\n  version: number;\n  /** Empty when nothing is selected. */\n  selection: Range;\n  /** The end of the selection that moves. */\n  caret: Position;\n}",
            },
            Declaration {
                name: "Document",
                declaration: "/** An open file. */\nexport interface Document {\n  path: string;\n  language: string;\n  /**\n   * Grows with every change of the text. A path never gets the same version twice while the\n   * application runs, also when the file is closed and opened again.\n   */\n  version: number;\n  /** How the file is indented: what `.editorconfig` and the settings say. */\n  indentation: Indentation;\n}",
            },
            Declaration {
                name: "DocumentEdits",
                declaration: "/**\n * The edits of one file. All ranges are in the same text, the one before the edits; the edits do not\n * overlap. Insertions at the same position are made in the order of the list, and before a replacement\n * that starts there.\n */\nexport interface DocumentEdits {\n  path: string;\n  /**\n   * The version of the open document the ranges belong to: if it is another one by now or the file is\n   * not open any more, the edits are refused (`documents.stale`). Absent when they belong to the text\n   * on the disk: if the file is open and has changes that are not saved, the edits are refused too.\n   */\n  version?: number;\n  edits: TextEdit[];\n}",
            },
            Declaration {
                name: "DocumentText",
                declaration: "export interface DocumentText {\n  version: number;\n  text: string;\n}",
            },
            Declaration {
                name: "Indentation",
                declaration: "export interface Indentation {\n  /** Columns. */\n  size: number;\n  tabs: boolean;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "Range",
                declaration: "/** From `start` up to and not including `end`, which is not before `start`. */\nexport interface Range {\n  start: Position;\n  end: Position;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "TextEdit",
                declaration: "/**\n * A replacement of a range; an empty range is an insertion, an empty text a deletion. Where the core\n * makes an edit, the line breaks of the new text, whatever they are, become the ones of the file.\n */\nexport interface TextEdit {\n  range: Range;\n  newText: string;\n}",
            },
        ],
    },
    Point {
        name: "diagnostics",
        kind: Kind::Service,
        summary: "What is wrong with the code.",
        text: "What is wrong with the code. The editor and the window Problems show it.",
        script: "diagnostics",
        table: None,
        functions: &[Function {
            qualified: "diagnostics.publish",
            script: "publish",
            text: "Replaces everything that the provider published about the file; an empty list takes it back. `provider` is the id of a language provider; when it is removed, so is what it published. `version` is the one of the open document the ranges belong to; an older one than published before is ignored. Of more than 10 000 diagnostics of a file the first ones are kept.",
            declaration: "publish(provider: string, path: string, version: number | undefined, diagnostics: readonly Diagnostic[]): void;",
            is_async: false,
            throws: true,
        }],
        types: &[
            Declaration {
                name: "Diagnostic",
                declaration: "export interface Diagnostic {\n  range: Range;\n  severity: Severity;\n  /** In the language of the provider. */\n  message: string;\n  /** `2304` */\n  code?: string;\n  /** Who found it, for showing: `ts`. */\n  source?: string;\n  tags: DiagnosticTag[];\n  /** Other places that explain it. */\n  related: RelatedPlace[];\n}",
            },
            Declaration {
                name: "DiagnosticTag",
                declaration: "export type DiagnosticTag = \"unnecessary\" | \"deprecated\";",
            },
            Declaration {
                name: "Location",
                declaration: "export interface Location {\n  path: string;\n  range: Range;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "Range",
                declaration: "/** From `start` up to and not including `end`, which is not before `start`. */\nexport interface Range {\n  start: Position;\n  end: Position;\n}",
            },
            Declaration {
                name: "RelatedPlace",
                declaration: "export interface RelatedPlace {\n  location: Location;\n  /** In the language of the provider. */\n  message: string;\n}",
            },
            Declaration {
                name: "Severity",
                declaration: "export type Severity = \"error\" | \"warning\" | \"information\" | \"hint\";",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "commands",
        kind: Kind::Service,
        summary: "Extension point \"commands\": actions with a stable id that Find Action, shortcuts and other plugins run.",
        text: "Extension point \"commands\": actions with a stable id that Find Action, shortcuts and other plugins run.",
        script: "commands",
        table: None,
        functions: &[Function {
            qualified: "commands.execute",
            script: "execute",
            text: "Starts a command of any plugin or of the core and returns without waiting for it to end. A command of a plugin with a `document-listener` is run when the plugin has handled the events that came before it, and the next event comes after the handler has reached its first `await`. The error says why the command was not started: it is unknown or the arguments do not fit. What the handler returns goes to the accounting of the plugin that owns the command; an error is shown to the user too.\n\nThe core registers its own commands the same way. The one a plugin may rely on in 0.4:\n\n- `editor.open-file`, parameter `path: text` (see `documents`): opens a file in an editor tab, and the focus with it. The optional parameters `line`, `character`, `end-line` and `end-character`, all `integer`, are a range (see `text`): it is selected, with the caret at its start. `line` is required for the other ones, `end-line` for `end-character`; `character` and `end-character` are 0 when absent; without `end-line` nothing is selected.\n\nA third-party plugin runs its own commands and `editor.open-file` without a permission; a command of another plugin or another one of the core needs the permission `commands` with its id (`permissions.not-granted`): a plugin does not do with the hands of another one what it may not do itself, such as `git.push`. What only a person does — the questions of the trust and of the permissions, the actions of the window Plugins — no permission allows (`permissions.not-granted`); the answer of a confirmation runs only from its question (`commands.confirmation-only`). `editor.open-file` moves what the person types into the file: a third-party plugin runs it only while a person waits for it, 5 s after they started a command of the plugin or did something in its window (`dialogs.not-asked`). Of a third-party plugin at most 1000 commands are started and have not ended, at most 64 of them in flight — their code has begun and waits at an `await` —, and a chain of commands that start each other is at most 8 deep (`call.too-many`): work for many events is collected and done by one command.",
            declaration: "execute(command: string, args: readonly Argument[]): void;",
            is_async: false,
            throws: true,
        }],
        types: &[
            Declaration {
                name: "Argument",
                declaration: "export interface Argument {\n  name: string;\n  value: Value;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "Value",
                declaration: "/** The value of a setting or of a command argument. */\nexport type Value =\n  | { tag: \"boolean\"; val: boolean }\n  | { tag: \"integer\"; val: number }\n  | { tag: \"number\"; val: number }\n  | { tag: \"text\"; val: string }\n  | { tag: \"texts\"; val: string[] };",
            },
        ],
    },
    Point {
        name: "settings",
        kind: Kind::Service,
        summary: "Extension point \"settings\": the schema of what a plugin lets its user configure.",
        text: "Extension point \"settings\": the schema of what a plugin lets its user configure.",
        script: "settings",
        table: None,
        functions: &[Function {
            qualified: "settings.get",
            script: "get",
            text: "The current value of a setting of any plugin or of the core.\n\nA third-party plugin reads its own settings and the ones of the core that say how the program looks and works; a setting of another plugin is refused, and so is one of the core that says something of the person: their directories, the words they taught the spelling (`permissions.foreign-setting`).",
            declaration: "get(key: string): Value;",
            is_async: false,
            throws: true,
        }],
        types: &[
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "Value",
                declaration: "/** The value of a setting or of a command argument. */\nexport type Value =\n  | { tag: \"boolean\"; val: boolean }\n  | { tag: \"integer\"; val: number }\n  | { tag: \"number\"; val: number }\n  | { tag: \"text\"; val: string }\n  | { tag: \"texts\"; val: string[] };",
            },
        ],
    },
    Point {
        name: "tool-windows",
        kind: Kind::Service,
        summary: "Extension point \"tool windows\": panels around the editor.",
        text: "Extension point \"tool windows\": panels around the editor. The plugin describes the content with data, the core draws it: a tree, a list, a text, a table or a form. A built-in plugin may draw a window itself (`native`).\n\nThe core asks for the content when it has to show it, and for a tree one level at a time, so a project with 100 thousand files costs as much as the part of it that is expanded. When the content changes, the plugin calls `refresh` and the core asks again.",
        script: "toolWindows",
        table: None,
        functions: &[
            Function {
                qualified: "tool-windows.refresh",
                script: "refresh",
                text: "Says that the content changed, so the core has to ask for it again. `parent` limits the change to the children of one tree node; absent means the whole window: the rows of a table in sight, the fields of a form. Returns without waiting. The core joins repeated calls and asks for nothing while the window is hidden. Only a tree has parents, and a `native` window has no content to ask for (`tool-windows.wrong-content`).",
                declaration: "refresh(window: string, parent: string | undefined): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "tool-windows.show",
                script: "show",
                text: "Shows the window and, with `focus`, moves the focus to it. Returns without waiting. A third-party plugin moves the focus only while a person waits for it, 5 s after they started a command of the plugin or did something in its window; otherwise the window is shown and the focus stays where it is.",
                declaration: "show(window: string, focus: boolean): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "tool-windows.toggle",
                script: "toggle",
                text: "Shows the window and moves the focus to it; hides it if it already has the focus. Returns without waiting. The focus of a window of a third-party plugin as with `show`.",
                declaration: "toggle(window: string): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "tool-windows.select",
                script: "select",
                text: "Selects a tree node or a list item by its id and scrolls it into sight, the nodes above it expanded, as when the user moves the selection there; the focus stays where it is and the plugin is not told `selected`: it chose the node itself. A node that the core has not got yet, such as a child it is still asking for, is selected when it comes, unless the user selects another one first. The last call wins. Returns without waiting. Only a tree, a list or a table has nodes: a row of a table is selected by its id (`tool-windows.wrong-content`).",
                declaration: "select(window: string, node: string): void;",
                is_async: false,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "project",
        kind: Kind::Service,
        summary: "The open project.",
        text: "The open project.",
        script: "project",
        table: None,
        functions: &[
            Function {
                qualified: "project.root",
                script: "root",
                text: "The absolute path of the root without symbolic links, as the system writes it: the one to tell other programs. The core recognizes a file of the project by this path and by the one that the project was opened with.",
                declaration: "root(): Promise<string>;",
                is_async: true,
                throws: false,
            },
            Function {
                qualified: "project.read-directory",
                script: "readDirectory",
                text: "The entries of a directory of the project, without its subdirectories' content, in no particular order. The root is the empty path. Entries whose names are not Unicode are left out.\n\nA third-party plugin needs the permission to read the directory (`permissions.files`), by its real path. Since 0.4.3 it reads a directory outside of the project too, by its absolute path (`absolute-path`), when a person allowed it that place; built-in plugins read the project only.",
                declaration: "readDirectory(path: string): Promise<DirectoryEntry[]>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "project.read-times",
                script: "readTimes",
                text: "When the entries of a directory were changed, in no particular order: a question of its own, since the disk is asked about each entry. An entry whose time the disk does not tell is left out. The path and the permission are the ones of `read-directory`. Added in 0.4.2.",
                declaration: "readTimes(path: string): Promise<EntryTime[]>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "project.absolute-path",
                script: "absolutePath",
                text: "The absolute path of a file or a directory, as the system writes it: for `documents.read`, `read-directory` and the command `editor.open-file`, and for a program, whose arguments nobody expands. `~/` at the beginning is the home directory of the person, as in `permissions.files` of `plugin.toml`, and here only: every other function takes `~` for a name in the project. The other paths are the ones of `documents`. The disk is not looked at: the file may not be there, and symbolic links stay as they are.\n\nA third-party plugin needs the permission to read or to write the file (`permissions.files`), by the path as it is written: a path in the home directory has the name of the person. Added in 0.4.3.",
                declaration: "absolutePath(path: string): string;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "project.is-trusted",
                script: "isTrusted",
                text: "Whether the user said that the project is trusted. A plugin runs nothing that the project brings, such as its programs and its scripts, while it is not; a third-party plugin runs no program at all then. A person trusts the project with the command `app.trust-project`, which no plugin runs.",
                declaration: "isTrusted(): boolean;",
                is_async: false,
                throws: false,
            },
        ],
        types: &[
            Declaration {
                name: "DirectoryEntry",
                declaration: "export interface DirectoryEntry {\n  name: string;\n  /** For a symbolic link it is the kind of what the link points to. */\n  kind: EntryKind;\n  symbolicLink: boolean;\n}",
            },
            Declaration {
                name: "EntryKind",
                declaration: "export type EntryKind = \"file\" | \"directory\" | \"other\";",
            },
            Declaration {
                name: "EntryTime",
                declaration: "/** When an entry of a directory was changed. */\nexport interface EntryTime {\n  name: string;\n  /** Milliseconds since the beginning of 1970, UTC. For a symbolic link it is the time of what the link points to. */\n  modified: number;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "search",
        kind: Kind::Service,
        summary: "Extension point \"search sources\": where the results of Search Everywhere and of Find in Files come from.",
        text: "Extension point \"search sources\": where the results of Search Everywhere and of Find in Files come from.",
        script: "search",
        table: None,
        functions: &[Function {
            qualified: "search.add",
            script: "add",
            text: "Adds results to a search that runs, at most 1000 at once. The answer says whether more are needed: not when there are enough of them and not when the search is cancelled. Results that are not needed are dropped. Returns at once.",
            declaration: "add(run: number, results: readonly SearchResult[]): boolean;",
            is_async: false,
            throws: true,
        }],
        types: &[
            Declaration {
                name: "ActionIcon",
                declaration: "/** What a tool window or a button is for. */\nexport type ActionIcon = \"project\" | \"structure\" | \"problems\" | \"find\" | \"search\" | \"settings\" | \"refresh\" | \"expand-all\" | \"collapse-all\" | \"previous\" | \"next\" | \"close\" | \"run\" | \"stop\" | \"branch\" | \"tag\" | \"stash\" | \"package\" | \"script\" | \"terminal\" | \"commit\" | \"history\" | \"plugin\" | \"sleeping\" | \"disabled\" | \"locked\" | \"draft\" | \"frozen\" | \"add\" | \"locate\";",
            },
            Declaration {
                name: "Argument",
                declaration: "export interface Argument {\n  name: string;\n  value: Value;\n}",
            },
            Declaration {
                name: "CommandTarget",
                declaration: "export interface CommandTarget {\n  /** The id of the command. */\n  command: string;\n  arguments: Argument[];\n}",
            },
            Declaration {
                name: "Icon",
                declaration: "/** What an icon stands for. Which picture it is, the core decides. */\nexport type Icon =\n  /** The type of a file. The payload is its name or its path. */\n  | { tag: \"file\"; val: string }\n  | { tag: \"directory\" }\n  | { tag: \"symbol\"; val: SymbolKind }\n  | { tag: \"severity\"; val: Severity }\n  | { tag: \"action\"; val: ActionIcon }\n  /**\n   * A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host\n   * reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of\n   * shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no\n   * second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.\n   * Added in 0.4.3.\n   */\n  | { tag: \"picture\"; val: string };",
            },
            Declaration {
                name: "Location",
                declaration: "export interface Location {\n  path: string;\n  range: Range;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "Range",
                declaration: "/** From `start` up to and not including `end`, which is not before `start`. */\nexport interface Range {\n  start: Position;\n  end: Position;\n}",
            },
            Declaration {
                name: "SearchResult",
                declaration: "export interface SearchResult {\n  /**\n   * The name of the file or of the symbol, the title of the action, the line of the text. Of more than\n   * 500 UTF-16 code units a part is shown, with the first match in it.\n   */\n  label: string;\n  /** The parts of the label that match, in order. */\n  matches: Span[];\n  /** Shown after the label: the directory, the symbol it is in. */\n  detail?: string;\n  icon?: Icon;\n  /**\n   * Of the results of a source the ones with a bigger rank come first, whenever they were added;\n   * then the ones that were added earlier.\n   */\n  rank: number;\n  target: SearchTarget;\n}",
            },
            Declaration {
                name: "SearchTarget",
                declaration: "/** What choosing a result does. */\nexport type SearchTarget =\n  /** Opens the file. The payload is the path. */\n  | { tag: \"file\"; val: string }\n  /** Opens the file at a place. The preview shows it too. */\n  | { tag: \"location\"; val: Location }\n  /** Runs the command. */\n  | { tag: \"command\"; val: CommandTarget };",
            },
            Declaration {
                name: "Severity",
                declaration: "export type Severity = \"error\" | \"warning\" | \"information\" | \"hint\";",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "Span",
                declaration: "/**\n * A part of a text of one line, such as a label: UTF-16 code units from the start of it, up to and\n * not including `end`.\n */\nexport interface Span {\n  start: number;\n  end: number;\n}",
            },
            Declaration {
                name: "SymbolKind",
                declaration: "/** What a name stands for. It decides the icon. */\nexport type SymbolKind = \"file\" | \"directory\" | \"module\" | \"class\" | \"interface\" | \"type-alias\" | \"enum\" | \"enum-member\" | \"function\" | \"method\" | \"constructor\" | \"property\" | \"variable\" | \"constant\" | \"type-parameter\" | \"keyword\" | \"text\";",
            },
            Declaration {
                name: "Value",
                declaration: "/** The value of a setting or of a command argument. */\nexport type Value =\n  | { tag: \"boolean\"; val: boolean }\n  | { tag: \"integer\"; val: number }\n  | { tag: \"number\"; val: number }\n  | { tag: \"text\"; val: string }\n  | { tag: \"texts\"; val: string[] };",
            },
        ],
    },
    Point {
        name: "status-bar",
        kind: Kind::Service,
        summary: "Extension point \"status items\": texts in the status bar.",
        text: "Extension point \"status items\": texts in the status bar.",
        script: "statusBar",
        table: None,
        functions: &[
            Function {
                qualified: "status-bar.update",
                script: "update",
                text: "Changes what the item shows; absent hides it. Returns at once.",
                declaration: "update(item: string, status: Status | undefined): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "status-bar.progress",
                script: "progress",
                text: "Says how far the call whose code runs now has come — a command, a search of a source, a background task —, or, with `none`, that what it said is over. The core shows it in the status bar once the call has gone on for 500 ms, and takes it away when the call ends: a command and a search are shown for as long as they run, a background task while it reports, until `none`. A report replaces the one before it; at most ten changes a second reach the screen. Outside such a call — in an event, at the top level of the module, after the call has ended — it does nothing: a plugin cannot keep the indicator while its call is over. No permission is needed: a plugin speaks of its own call only. A message of the report must be in the strings of the plugin (`strings.missing-text`).",
                declaration: "progress(report: ProgressReport | undefined): void;",
                is_async: false,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "ActionIcon",
                declaration: "/** What a tool window or a button is for. */\nexport type ActionIcon = \"project\" | \"structure\" | \"problems\" | \"find\" | \"search\" | \"settings\" | \"refresh\" | \"expand-all\" | \"collapse-all\" | \"previous\" | \"next\" | \"close\" | \"run\" | \"stop\" | \"branch\" | \"tag\" | \"stash\" | \"package\" | \"script\" | \"terminal\" | \"commit\" | \"history\" | \"plugin\" | \"sleeping\" | \"disabled\" | \"locked\" | \"draft\" | \"frozen\" | \"add\" | \"locate\";",
            },
            Declaration {
                name: "Icon",
                declaration: "/** What an icon stands for. Which picture it is, the core decides. */\nexport type Icon =\n  /** The type of a file. The payload is its name or its path. */\n  | { tag: \"file\"; val: string }\n  | { tag: \"directory\" }\n  | { tag: \"symbol\"; val: SymbolKind }\n  | { tag: \"severity\"; val: Severity }\n  | { tag: \"action\"; val: ActionIcon }\n  /**\n   * A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host\n   * reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of\n   * shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no\n   * second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.\n   * Added in 0.4.3.\n   */\n  | { tag: \"picture\"; val: string };",
            },
            Declaration {
                name: "Label",
                declaration: "/** What a node of a tree, an item of a list, a cell of a table or a choice says. */\nexport type Label =\n  /**\n   * A text of the string resources of the plugin, such as an action or a note: \"No package.json in the\n   * project\", \"Checkout\".\n   */\n  | { tag: \"message\"; val: Message }\n  /**\n   * Data shown as it is, such as the name of a file or of a branch. Of more than 500 UTF-16 code units a\n   * part is shown.\n   */\n  | { tag: \"data\"; val: string };",
            },
            Declaration {
                name: "Message",
                declaration: "/**\n * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the\n * argument `name`. The values are data, such as the name of a file or a version: they are shown as\n * they are.\n */\nexport interface Message {\n  key: string;\n  arguments: MessageArgument[];\n}",
            },
            Declaration {
                name: "MessageArgument",
                declaration: "export interface MessageArgument {\n  name: string;\n  value: string;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "ProgressReport",
                declaration: "/**\n * How far the call of the plugin whose code runs has come (added in 0.4.1): the indicator of operations at the\n * right of the status bar and its list show it. The plugin gives data, the core draws.\n */\nexport interface ProgressReport {\n  /**\n   * What the call does, one line: \"Fetching origin\", \"Indexing\". Absent: what the core calls the call — the title\n   * of a command, the words of a search, else the name of the plugin.\n   */\n  title?: Label;\n  /** What exactly now: a file, a phase, \"120 of 300 files\". Data of more than 500 UTF-16 code units is cut. */\n  detail?: Label;\n  /**\n   * How much is done, from 0 to 1: a value below or above is the nearest end, not a number is absent. Absent:\n   * unknown — the bar only shows that the work goes on.\n   */\n  fraction?: number;\n  /**\n   * A person may stop the work with the button of the list of operations: the core drops the future of the\n   * background task at its next `await`, as when its contribution is removed. Only a background task, and not while\n   * it is marked with `background.finish-before-leaving`: the core never cuts what changes the files. A command\n   * has no button; a search has one whatever this says.\n   */\n  stoppable: boolean;\n}",
            },
            Declaration {
                name: "Severity",
                declaration: "export type Severity = \"error\" | \"warning\" | \"information\" | \"hint\";",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "Status",
                declaration: "export interface Status {\n  /** A word or two: of more than 60 characters of a third-party plugin a part is shown. The tooltip says the rest. */\n  text: Message;\n  /** Shown when the pointer is over the item. */\n  tooltip?: Message;\n  level: StatusLevel;\n  /**\n   * Run when the user presses the item. A command that shows a list of choices above the item calls\n   * `pick-lists.show` with the anchor `status-item`.\n   */\n  command?: string;\n  /** Shown before the text. */\n  icon?: Icon;\n}",
            },
            Declaration {
                name: "StatusLevel",
                declaration: "export type StatusLevel = \"normal\" | \"busy\" | \"warning\" | \"error\";",
            },
            Declaration {
                name: "SymbolKind",
                declaration: "/** What a name stands for. It decides the icon. */\nexport type SymbolKind = \"file\" | \"directory\" | \"module\" | \"class\" | \"interface\" | \"type-alias\" | \"enum\" | \"enum-member\" | \"function\" | \"method\" | \"constructor\" | \"property\" | \"variable\" | \"constant\" | \"type-parameter\" | \"keyword\" | \"text\";",
            },
        ],
    },
    Point {
        name: "notifications",
        kind: Kind::Service,
        summary: "Extension point \"notifications\": messages that the user can act on.",
        text: "Extension point \"notifications\": messages that the user can act on.",
        script: "notifications",
        table: None,
        functions: &[
            Function {
                qualified: "notifications.show",
                script: "show",
                text: "Shows the notification until the user closes it or `hide` is called. One that only informs — the severity `information` and no buttons — hides by itself 10 s after it was shown, counted while the pointer is not over it; every notification stays in the history of the window. If it is shown already, with these arguments from now on. The arguments replace `%{name}` in the text. Returns at once.\n\nOf a third-party plugin the last 3 are on the screen, the last 20 in the history, and of a text of more than 2000 characters a part is shown.",
                declaration: "show(notification: string, arguments: readonly MessageArgument[]): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "notifications.hide",
                script: "hide",
                text: "Hides the notification if it is shown. Returns at once.",
                declaration: "hide(notification: string): void;",
                is_async: false,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "MessageArgument",
                declaration: "export interface MessageArgument {\n  name: string;\n  value: string;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "processes",
        kind: Kind::Service,
        summary: "Extension point \"processes\": other programs, such as a linter or a script that a task runs.",
        text: "Extension point \"processes\": other programs, such as a linter or a script that a task runs. Open to third-party plugins since 0.4, with two rules: the program of `start` is one that the permission `processes` names, compared as `process-command.program` writes it (`permissions.not-granted`), and the process gets a clean environment: of the application's variables only `PATH`, `HOME`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `LANG`, `LC_ALL`, `LC_CTYPE` and `TERM`, with `PATH` the one of the shell of the user (see `start`), then the changes of the command. The contribution owns the process, the call names the program.\n\nWhat a process reads and writes is bytes, `Uint8Array` in TypeScript: `new TextEncoder().encode(text)` gives the bytes of a text in UTF-8, and one `TextDecoder` for an output gives the text of its parts, `decode(part, { stream: true })` — a letter may be cut between two of them.\n\nA process belongs to a contribution. When that is removed and when the application quits, the core closes the input of the process and 50 ms later ends it; a process with a pseudoterminal is ended without the end of its input, which would end a shell that does not pass its hang-up on to its jobs.\n\nA process leads a process group of its own, and the core ends the whole group: what the program started does not outlive it, such as the `ssh` of a `git` that is killed. A program that leaves its group on purpose, such as a daemon, does. The end of a process without a pseudoterminal is `SIGTERM` to its group, so that the program cleans up after itself (`git` removes its `index.lock`), and `SIGKILL` 300 ms later (30 ms when the application quits; 5 s for a process to finish before leaving, also when the application quits, so that it cleans up on a busy machine) or when it has ended. Nobody waits for that time. The end of a process with a pseudoterminal is `SIGHUP` to its program and to the group in the foreground, and 2 s later (30 ms when the application quits), if the program has not left, `SIGKILL` to them and `SIGHUP` to the other groups of its session, whose jobs the program could not end.",
        script: "processes",
        table: None,
        functions: &[
            Function {
                qualified: "processes.start",
                script: "start",
                text: "Starts a program and returns the number of the process. `process` is the id of the contribution.\n\nWhile the project is not trusted, a program inside of it is not started (`processes.untrusted`). That another program does not run the code of the project is up to the plugin. A call that is dropped leaves no process behind.\n\nA third-party plugin runs no program at all in a project that is not trusted (`processes.untrusted`); gives no value to a variable that the core gives the program itself — `HOME`, `PATH`, `SHELL`, `USER`, `LOGNAME`, `TMPDIR`, `LANG`, `LC_*`, `TERM`, `XDG_*` and the like — and sets or removes none of the ones that change what a program runs, such as `NODE_OPTIONS`, `DYLD_*`, `GIT_*` (`processes.forbidden-environment`); its other names are its own. Its directory is in the project by its real path (`processes.outside-project`). Its program by its name is looked for in the directories of the `PATH` of the shell of the user, which the program gets: the login shell of the user, interactive, with the environment of the application, prints it once a process, when a program of a third-party plugin starts for the first time. It runs at most 16 programs at once (`processes.too-many`). A shell that does not answer within 5 s, or answers with something that is not a `PATH`, leaves the `PATH` of the application, and `processes.cannot-start` of a program that is not there says why.",
                declaration: "start(process: string, command: ProcessCommand): Promise<number>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "processes.write",
                script: "write",
                text: "Puts bytes into the queue of the input of the process and returns at once. When more than 16 MiB are waiting there, nothing is added (`processes.queue-full`): the process does not read.",
                declaration: "write(process: number, data: Uint8Array): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "processes.close-input",
                script: "closeInput",
                text: "Closes the input of the process when what is in the queue is written. For a pseudoterminal: when the program reads, it gets the end of its input.",
                declaration: "closeInput(process: number): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "processes.read",
                script: "read",
                text: "The next part of what the process writes, in order for each of the two outputs. Waits until there is one. While the plugin does not read, the core keeps a little of it and the process waits; a call that is dropped loses nothing. After `exited` there is nothing to read (`processes.ended`).",
                declaration: "read(process: number): Promise<ProcessOutput>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "processes.kill",
                script: "kill",
                text: "Ends the process and its group: `SIGTERM`, then `SIGKILL` (see above). Returns at once; `read` gives `exited` when it is gone. The rest of the output need not be read: the core forgets the process when it is gone. Does nothing to a process that has ended.",
                declaration: "kill(process: number): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "processes.finish-before-leaving",
                script: "finishBeforeLeaving",
                text: "The process changes the files of the user and is not to be cut in the middle, such as a `git checkout`: before its project closes and before the application quits by its command, the core waits for its end, 30 s at most, and says `doing` meanwhile; the user may stop waiting. Then it is ended as any other. A process with a pseudoterminal, and one that has ended, is not waited for; the call does nothing to it.",
                declaration: "finishBeforeLeaving(process: number, doing: Message): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "processes.resize",
                script: "resize",
                text: "Changes the size of the pseudoterminal of the process; the program is told (`SIGWINCH`). Only a process with a `terminal` has one (`processes.not-a-terminal`). Returns at once.",
                declaration: "resize(process: number, size: TerminalSize): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "processes.foreground",
                script: "foreground",
                text: "What runs in the foreground of the pseudoterminal of the process; absent when nothing does, such as after its end. Answers at once from the system. Only a process with a `terminal` has one (`processes.not-a-terminal`).",
                declaration: "foreground(process: number): ForegroundGroup | undefined;",
                is_async: false,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "EnvironmentVariable",
                declaration: "export interface EnvironmentVariable {\n  name: string;\n  /** Absent removes the variable, such as a `GIT_DIR` that the application was started with. */\n  value?: string;\n}",
            },
            Declaration {
                name: "ForegroundGroup",
                declaration: "/** Who has the pseudoterminal of a process now. */\nexport interface ForegroundGroup {\n  /** The name of the program that leads the process group in the foreground: `zsh`, `npm`, `vim`. */\n  program: string;\n  /** Its current directory, absolute, as the system writes it; absent when the system does not say. */\n  directory?: string;\n  /** The group is the one of the process itself: a shell waits for a command. */\n  leader: boolean;\n}",
            },
            Declaration {
                name: "Message",
                declaration: "/**\n * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the\n * argument `name`. The values are data, such as the name of a file or a version: they are shown as\n * they are.\n */\nexport interface Message {\n  key: string;\n  arguments: MessageArgument[];\n}",
            },
            Declaration {
                name: "MessageArgument",
                declaration: "export interface MessageArgument {\n  name: string;\n  value: string;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "ProcessCommand",
                declaration: "export interface ProcessCommand {\n  /**\n   * The path of the program, see `documents`, or a name without separators, which is looked for in\n   * the directories of `PATH`.\n   */\n  program: string;\n  arguments: string[];\n  /** Absent means `project.root`. */\n  directory?: string;\n  /** Changes of the environment of the application, in this order. */\n  environment: EnvironmentVariable[];\n  /**\n   * What the program gets as the first word of its command line instead of its path, such as `-zsh` for\n   * a login shell.\n   */\n  argv0?: string;\n  /**\n   * Present: the process gets a pseudoterminal of this size for its input and both of its outputs, and\n   * is the leader of a session of its own with the pseudoterminal as the controlling terminal: a shell,\n   * a program that draws on the screen. `read` gives `standard` only, the outputs mixed as on a screen;\n   * `write` is typing. `kill` and the end of the contribution send the group of the session `SIGHUP`,\n   * and 500 ms later `SIGKILL`.\n   */\n  terminal?: TerminalSize;\n}",
            },
            Declaration {
                name: "ProcessOutput",
                declaration: "export type ProcessOutput =\n  /** Bytes of the standard output, at most 64 KiB. */\n  | { tag: \"standard\"; val: Uint8Array }\n  /** Bytes of the error output, at most 64 KiB. */\n  | { tag: \"error\"; val: Uint8Array }\n  /**\n   * The last one: everything the process wrote was read. The payload is the exit code; there is none\n   * when the process was killed.\n   */\n  | { tag: \"exited\"; val: number | undefined };",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "TerminalSize",
                declaration: "/** The size of a pseudoterminal in cells. */\nexport interface TerminalSize {\n  columns: number;\n  rows: number;\n}",
            },
        ],
    },
    Point {
        name: "pick-lists",
        kind: Kind::Service,
        summary: "Extension point \"pick lists\": a short list of choices with a field to filter it, such as the branches of the repository.",
        text: "Extension point \"pick lists\": a short list of choices with a field to filter it, such as the branches of the repository. The plugin gives the items when the list is shown; the core draws the list, filters it by what the user types and runs the command of the chosen item.\n\nOpen to third-party plugins since 0.4: the core writes the name of the plugin that shows a list over it, so that a plugin does not pass for the application.",
        script: "pickLists",
        table: None,
        functions: &[Function {
            qualified: "pick-lists.show",
            script: "show",
            text: "Shows the list and returns at once; the core asks `pick-list-handler.items` for its items with `context`, such as the branch whose actions the list offers. Whatever was shown before closes. When the user closes the list, nothing is run. A third-party plugin shows one only while a person waits for it, as `dialogs.ask-text` (`dialogs.not-asked`), and only over its own status item or in the middle.",
            declaration: "show(list: string, context: string | undefined, anchor: PickAnchor): void;",
            is_async: false,
            throws: true,
        }],
        types: &[
            Declaration {
                name: "PickAnchor",
                declaration: "/** Where the list is shown. */\nexport type PickAnchor =\n  /** In the middle of the window at the top, as Search Everywhere. */\n  | { tag: \"center\" }\n  /** Above a status item of the plugin, the payload is its id; in the middle while it is not shown. */\n  | { tag: \"status-item\"; val: string };",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "dialogs",
        kind: Kind::Service,
        summary: "Extension points \"text prompts\" and \"confirmations\": a field where the user types one line, such as the name of a new branch, and a question whether to do something that cannot be undone, such as deleting a stash.",
        text: "Extension points \"text prompts\" and \"confirmations\": a field where the user types one line, such as the name of a new branch, and a question whether to do something that cannot be undone, such as deleting a stash. The answer goes to a command: the user takes longer than any call may wait.\n\nOpen to third-party plugins since 0.4: the core writes the name of the plugin that asks in the dialog, so that a plugin does not pass for the application.",
        script: "dialogs",
        table: None,
        functions: &[
            Function {
                qualified: "dialogs.ask-text",
                script: "askText",
                text: "Shows the field with `initial` in it, selected, and returns at once. `error` is shown under it: why the answer before was not taken, such as a name of a branch that is taken. The command of the prompt gets `arguments` together with `text`, such as the branch the new one starts from. Whatever was shown before closes. A third-party plugin asks only while a person waits for it: 5 s after they started a command of the plugin — its keys, a menu, Find Action, a button, the button of its notification, its search result — or did something in its window (`dialogs.not-asked`). What the core asks the plugin for a person, such as quick fixes, is not such a command. Otherwise it shows a notification with a button. `initial` is a line of at most 10 000 bytes (`call.too-big`).",
                declaration: "askText(prompt: string, initial: string, error: Message | undefined, arguments: readonly Argument[]): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "dialogs.confirm",
                script: "confirm",
                text: "Shows the question and returns at once. Whatever was shown before closes. Added in 0.4. A third-party plugin asks only while a person waits for it, as `ask-text` (`dialogs.not-asked`).",
                declaration: "confirm(confirmation: string, texts: readonly MessageArgument[], arguments: readonly Argument[]): void;",
                is_async: false,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "Argument",
                declaration: "export interface Argument {\n  name: string;\n  value: Value;\n}",
            },
            Declaration {
                name: "Message",
                declaration: "/**\n * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the\n * argument `name`. The values are data, such as the name of a file or a version: they are shown as\n * they are.\n */\nexport interface Message {\n  key: string;\n  arguments: MessageArgument[];\n}",
            },
            Declaration {
                name: "MessageArgument",
                declaration: "export interface MessageArgument {\n  name: string;\n  value: string;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "Value",
                declaration: "/** The value of a setting or of a command argument. */\nexport type Value =\n  | { tag: \"boolean\"; val: boolean }\n  | { tag: \"integer\"; val: number }\n  | { tag: \"number\"; val: number }\n  | { tag: \"text\"; val: string }\n  | { tag: \"texts\"; val: string[] };",
            },
        ],
    },
    Point {
        name: "terminals",
        kind: Kind::Service,
        summary: "Extension point \"terminal providers\": a program in a tab of the terminal, such as a script of `package.json` that the user watches and answers.",
        text: "Extension point \"terminal providers\": a program in a tab of the terminal, such as a script of `package.json` that the user watches and answers. One plugin gives the terminal, others run programs in it through the core: a plugin never calls another one, and a build without the terminal works, with an error for the ones that ask (`terminals.no-provider`).\n\nThe provider is a built-in plugin, one in a registry (`contribution.only-one`). `run`, `wait` and `stop` are open to third-party plugins since 0.4: the program is one that the permission `processes` names, and its environment is clean, as in `processes`.",
        script: "terminals",
        table: None,
        functions: &[
            Function {
                qualified: "terminals.run",
                script: "run",
                text: "Runs a program in a new tab of the terminal and returns the number of the run, when the provider has taken it. `title` is the title of the tab, data shown as it is, such as the name of a script. The program runs in the pseudoterminal of the tab, not typed into a shell; a program by its name the provider may start through the shell of the user, so that it finds what the files of the shell put into `PATH`. Its `terminal` is the size of the tab, whatever `command` says. The tab stays after the end, with the code.\n\nWhile the project is not trusted, nothing is run (`terminals.untrusted`): a plugin runs nothing the project brings. What the user types into a shell is not a call. Without a provider: `terminals.no-provider`. The environment and the directory of a run of a third-party plugin follow the rules of `processes.start`, and so does its program: the core finds a name in the `PATH` of the shell of the user (`processes.cannot-start` when it is not there) and gives the provider the program by its absolute path with that `PATH`; the provider starts it as it is, never through the shell, whose files would run with the variables of the plugin. A third-party plugin runs at most 8 programs at once in the terminal and starts at most 20 within a minute (`processes.too-many`): each has a tab that stays.",
                declaration: "run(title: string, command: ProcessCommand): Promise<number>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "terminals.wait",
                script: "wait",
                text: "Completes when the program of the run has ended: its exit code, none when it was killed. Answers at once for a run that has ended. A call that is dropped changes nothing.",
                declaration: "wait(run: number): Promise<number | undefined>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "terminals.stop",
                script: "stop",
                text: "Ends the program of the run, as `processes.kill` does; the tab stays. Returns at once.",
                declaration: "stop(run: number): void;",
                is_async: false,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "EnvironmentVariable",
                declaration: "export interface EnvironmentVariable {\n  name: string;\n  /** Absent removes the variable, such as a `GIT_DIR` that the application was started with. */\n  value?: string;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "ProcessCommand",
                declaration: "export interface ProcessCommand {\n  /**\n   * The path of the program, see `documents`, or a name without separators, which is looked for in\n   * the directories of `PATH`.\n   */\n  program: string;\n  arguments: string[];\n  /** Absent means `project.root`. */\n  directory?: string;\n  /** Changes of the environment of the application, in this order. */\n  environment: EnvironmentVariable[];\n  /**\n   * What the program gets as the first word of its command line instead of its path, such as `-zsh` for\n   * a login shell.\n   */\n  argv0?: string;\n  /**\n   * Present: the process gets a pseudoterminal of this size for its input and both of its outputs, and\n   * is the leader of a session of its own with the pseudoterminal as the controlling terminal: a shell,\n   * a program that draws on the screen. `read` gives `standard` only, the outputs mixed as on a screen;\n   * `write` is typing. `kill` and the end of the contribution send the group of the session `SIGHUP`,\n   * and 500 ms later `SIGKILL`.\n   */\n  terminal?: TerminalSize;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "TerminalSize",
                declaration: "/** The size of a pseudoterminal in cells. */\nexport interface TerminalSize {\n  columns: number;\n  rows: number;\n}",
            },
        ],
    },
    Point {
        name: "system",
        kind: Kind::Service,
        summary: "The operating system, and what the sandbox of a third-party plugin has of it.",
        text: "The operating system, and what the sandbox of a third-party plugin has of it.\n\nThe code of a third-party plugin runs in a sandbox of JavaScript without a browser and without Node: no `fetch`, no `Intl`, no `require` or `process`; bytes are `Uint8Array`, and `TextEncoder` and `TextDecoder` are for UTF-8 only. `Date` gives the real time in UTC whatever zone the person is in: `getTimezoneOffset()` is `0` and `getHours()` is the hour in UTC. The offset of the person is not given: ask for it in a setting of the plugin, or show UTC and say so.",
        script: "system",
        table: None,
        functions: &[Function {
            qualified: "system.open-url",
            script: "openUrl",
            text: "Opens a link with the application the system has for it: the browser, the mail program. Only the schemes `http`, `https` and `mailto`, without spaces and control characters (`system.unsupported-url`); a file is opened by the editor (`editor.open-file`). Ends when the system has taken the link (`system.cannot-open`).\n\nA third-party plugin needs the permission `network` with the host of the link, since what is in the link goes out with it; `mailto` is not for third-party plugins. The browser comes over what the person does, so a third-party plugin opens a link only while a person waits for it, as `dialogs.ask-text` (`dialogs.not-asked`).",
            declaration: "openUrl(url: string): Promise<void>;",
            is_async: true,
            throws: true,
        }],
        types: &[
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "storage",
        kind: Kind::Service,
        summary: "The data of a plugin: values by keys that the plugin keeps between the runs of the application, such as the mode of a view or the last query.",
        text: "The data of a plugin: values by keys that the plugin keeps between the runs of the application, such as the mode of a view or the last query. The core keeps them outside of the folder of the plugin and of the project: one store of a plugin everywhere and one in each project. A plugin reaches only its own stores, built-in plugins too; no permission is needed.",
        script: "storage",
        table: None,
        functions: &[
            Function {
                qualified: "storage.get",
                script: "get",
                text: "The value of a key; absent when there is none. From memory.",
                declaration: "get(store: Store, key: string): string | undefined;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "storage.keys",
                script: "keys",
                text: "The keys that start with `prefix`, in the order of their bytes; an empty prefix gives all. From memory.",
                declaration: "keys(store: Store, prefix: string): string[];",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "storage.set",
                script: "set",
                text: "Changes the value of a key in memory at once; absent removes the key. The core writes the store to the disk later, whole, together with other changes, and when the plugin is removed or the application quits. A key is 1 to 256 bytes without control characters (`storage.invalid-key`); a value is at most 1 MiB, a store at most 8 MiB (`storage.too-big`). A value is text: what is not, such as JSON, the plugin writes as text.",
                declaration: "set(store: Store, key: string, value: string | undefined): void;",
                is_async: false,
                throws: true,
            },
            Function {
                qualified: "storage.flush",
                script: "flush",
                text: "Ends when what was set before the call is on the disk.",
                declaration: "flush(store: Store): Promise<void>;",
                is_async: true,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "Store",
                declaration: "/** Which store of the plugin. */\nexport type Store = \"global\" | \"project\";",
            },
        ],
    },
    Point {
        name: "clipboard",
        kind: Kind::Service,
        summary: "Text on the clipboard of the system.",
        text: "Text on the clipboard of the system. A third-party plugin needs the permission `clipboard` with `read` or `write`.",
        script: "clipboard",
        table: None,
        functions: &[
            Function {
                qualified: "clipboard.read-text",
                script: "readText",
                text: "The text on the clipboard; absent when there is none, such as when it holds a picture.",
                declaration: "readText(): Promise<string | undefined>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "clipboard.write-text",
                script: "writeText",
                text: "Puts a text on the clipboard in place of what is there; at most 4 MiB (`clipboard.too-big`).",
                declaration: "writeText(text: string): Promise<void>;",
                is_async: true,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "secrets",
        kind: Kind::Service,
        summary: "The plugin's own secrets, such as a token of a service, in the keychain of the system: never in a file of the plugin, of the settings or of the project, never in a recording of calls.",
        text: "The plugin's own secrets, such as a token of a service, in the keychain of the system: never in a file of the plugin, of the settings or of the project, never in a recording of calls. A plugin reaches only its own; a third-party plugin needs the permission `secrets`. The system may ask the user, so the calls may take seconds.",
        script: "secrets",
        table: None,
        functions: &[
            Function {
                qualified: "secrets.get",
                script: "get",
                text: "The value of a secret; absent when there is none. A name is 1 to 128 bytes without control characters (`secrets.invalid-name`).",
                declaration: "get(name: string): Promise<string | undefined>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "secrets.set",
                script: "set",
                text: "Keeps a secret in place of the one with the same name; a value is at most 16 KiB (`secrets.too-big`).",
                declaration: "set(name: string, value: string): Promise<void>;",
                is_async: true,
                throws: true,
            },
            Function {
                qualified: "secrets.delete",
                script: "delete",
                text: "Removes a secret; one that is not there is nothing to do.",
                declaration: "delete(name: string): Promise<void>;",
                is_async: true,
                throws: true,
            },
        ],
        types: &[
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "leaving",
        kind: Kind::Service,
        summary: "Something of the plugin would be lost if its project closed or the application quit now, such as a program that runs in the foreground of a terminal.",
        text: "Something of the plugin would be lost if its project closed or the application quit now, such as a program that runs in the foreground of a terminal. The core asks the user before it closes the project or quits by its command, with every mark in one question, and calls no plugin then. A process that changes files and must not be cut waits instead: `processes.finish-before-leaving`.",
        script: "leaving",
        table: None,
        functions: &[Function {
            qualified: "leaving.mark",
            script: "mark",
            text: "A message while there is something to lose: what the question says of the plugin, such as \"npm run dev runs in the terminal\"; absent when it is over. A plugin has one mark: a call replaces the one before. The mark ends with the plugin. Returns at once.",
            declaration: "mark(doing: Message | undefined): void;",
            is_async: false,
            throws: true,
        }],
        types: &[
            Declaration {
                name: "Message",
                declaration: "/**\n * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the\n * argument `name`. The values are data, such as the name of a file or a version: they are shown as\n * they are.\n */\nexport interface Message {\n  key: string;\n  arguments: MessageArgument[];\n}",
            },
            Declaration {
                name: "MessageArgument",
                declaration: "export interface MessageArgument {\n  name: string;\n  value: string;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
        ],
    },
    Point {
        name: "decorations",
        kind: Kind::Service,
        summary: "Extension point \"decoration sources\": how a plugin marks the text in the editor beyond diagnostics, such as the lines a test covers or a value next to its name.",
        text: "Extension point \"decoration sources\": how a plugin marks the text in the editor beyond diagnostics, such as the lines a test covers or a value next to its name. The plugin gives the decorations of a file as data; the core draws them, in the colors of the roles of the current theme, so both themes keep their contrast. Open to third-party plugins.",
        script: "decorations",
        table: None,
        functions: &[Function {
            qualified: "decorations.set",
            script: "set",
            text: "Replaces everything that the source set for the file; an empty list takes it back. `source` is the id of a decoration source of the plugin; when it is removed, so is what it set. `version` is the one of the open document the ranges belong to; an older one than set before is ignored, and ranges move with the edits made after it. Of more than 10 000 decorations of a file the first ones are kept. Returns at once.",
            declaration: "set(source: string, path: string, version: number | undefined, decorations: readonly Decoration[]): void;",
            is_async: false,
            throws: true,
        }],
        types: &[
            Declaration {
                name: "ActionIcon",
                declaration: "/** What a tool window or a button is for. */\nexport type ActionIcon = \"project\" | \"structure\" | \"problems\" | \"find\" | \"search\" | \"settings\" | \"refresh\" | \"expand-all\" | \"collapse-all\" | \"previous\" | \"next\" | \"close\" | \"run\" | \"stop\" | \"branch\" | \"tag\" | \"stash\" | \"package\" | \"script\" | \"terminal\" | \"commit\" | \"history\" | \"plugin\" | \"sleeping\" | \"disabled\" | \"locked\" | \"draft\" | \"frozen\" | \"add\" | \"locate\";",
            },
            Declaration {
                name: "Argument",
                declaration: "export interface Argument {\n  name: string;\n  value: Value;\n}",
            },
            Declaration {
                name: "ColorRole",
                declaration: "/** What a color is used for. */\nexport type ColorRole = \"background\" | \"foreground\" | \"muted-foreground\" | \"border\" | \"accent\" | \"accent-foreground\" | \"focus-border\" | \"selection\" | \"caret\" | \"link\" | \"panel-background\" | \"panel-foreground\" | \"title-bar-background\" | \"status-bar-background\" | \"tab-bar-background\" | \"tab-active-background\" | \"tab-active-foreground\" | \"row-hover-background\" | \"row-selected-background\" | \"popup-background\" | \"popup-foreground\" | \"input-border\" | \"scrollbar\" | \"error\" | \"warning\" | \"success\" | \"info\" | \"muted-background\" | \"vcs-added\" | \"vcs-modified\" | \"vcs-deleted\" | \"vcs-renamed\" | \"vcs-untracked\" | \"vcs-ignored\" | \"vcs-conflicted\" | \"graph1\" | \"graph2\" | \"graph3\" | \"graph4\" | \"graph5\" | \"graph6\" | \"graph7\" | \"graph8\" | \"terminal-foreground\" | \"terminal-background\" | \"terminal-cursor\" | \"terminal-selection\" | \"ansi-black\" | \"ansi-red\" | \"ansi-green\" | \"ansi-yellow\" | \"ansi-blue\" | \"ansi-magenta\" | \"ansi-cyan\" | \"ansi-white\" | \"ansi-bright-black\" | \"ansi-bright-red\" | \"ansi-bright-green\" | \"ansi-bright-yellow\" | \"ansi-bright-blue\" | \"ansi-bright-magenta\" | \"ansi-bright-cyan\" | \"ansi-bright-white\";",
            },
            Declaration {
                name: "CommandTarget",
                declaration: "export interface CommandTarget {\n  /** The id of the command. */\n  command: string;\n  arguments: Argument[];\n}",
            },
            Declaration {
                name: "Decoration",
                declaration: "export interface Decoration {\n  range: Range;\n  kind: DecorationKind;\n}",
            },
            Declaration {
                name: "DecorationKind",
                declaration: "export type DecorationKind =\n  | { tag: \"underline\"; val: Underline }\n  /** A line through the text. */\n  | { tag: \"strikethrough\" }\n  /** The text stands back, as code that is not used. */\n  | { tag: \"faded\" }\n  | { tag: \"text-color\"; val: ColorRole }\n  /** Behind the text of the range, up to the end of the text of each line. */\n  | { tag: \"background\"; val: ColorRole }\n  /** An icon on the margin of the first line of the range. */\n  | { tag: \"gutter-icon\"; val: GutterIcon }\n  /** A mark on the scroll bar at the lines of the range. */\n  | { tag: \"ruler\"; val: ColorRole };",
            },
            Declaration {
                name: "GutterIcon",
                declaration: "export interface GutterIcon {\n  icon: Icon;\n  /** Shown when the pointer is over the icon. */\n  tooltip?: Message;\n  /** Run when the user clicks the icon. */\n  command?: CommandTarget;\n}",
            },
            Declaration {
                name: "Icon",
                declaration: "/** What an icon stands for. Which picture it is, the core decides. */\nexport type Icon =\n  /** The type of a file. The payload is its name or its path. */\n  | { tag: \"file\"; val: string }\n  | { tag: \"directory\" }\n  | { tag: \"symbol\"; val: SymbolKind }\n  | { tag: \"severity\"; val: Severity }\n  | { tag: \"action\"; val: ActionIcon }\n  /**\n   * A picture of a third-party plugin: a file `.svg` in the folder `icons` of the plugin, `icons/words.svg`. The host\n   * reads the folder before any code of the plugin runs, at most 100 files of at most 16 KiB each. A picture is made of\n   * shapes only — no script, link, style, text or picture in it — and is drawn in one color of the theme, so it needs no\n   * second one for the dark theme (`icons.invalid-picture`). A picture that is not there is drawn as the icon `plugin`.\n   * Added in 0.4.3.\n   */\n  | { tag: \"picture\"; val: string };",
            },
            Declaration {
                name: "Message",
                declaration: "/**\n * A text of the plugin's string resources. `%{name}` in it is replaced with the value of the\n * argument `name`. The values are data, such as the name of a file or a version: they are shown as\n * they are.\n */\nexport interface Message {\n  key: string;\n  arguments: MessageArgument[];\n}",
            },
            Declaration {
                name: "MessageArgument",
                declaration: "export interface MessageArgument {\n  name: string;\n  value: string;\n}",
            },
            Declaration {
                name: "Position",
                declaration: "export interface Position {\n  line: number;\n  /** UTF-16 code units from the start of the line. */\n  character: number;\n}",
            },
            Declaration {
                name: "Range",
                declaration: "/** From `start` up to and not including `end`, which is not before `start`. */\nexport interface Range {\n  start: Position;\n  end: Position;\n}",
            },
            Declaration {
                name: "Severity",
                declaration: "export type Severity = \"error\" | \"warning\" | \"information\" | \"hint\";",
            },
            Declaration {
                name: "SourcePlace",
                declaration: "/** A place in a file of a plugin. */\nexport interface SourcePlace {\n  /** Relative to the folder of the plugin, `/` between the names: `plugin.toml`, `src/main.ts`. */\n  path: string;\n  /** See `text`: from zero, the column in UTF-16 code units. A person reads one more of each. */\n  position: Position;\n}",
            },
            Declaration {
                name: "SymbolKind",
                declaration: "/** What a name stands for. It decides the icon. */\nexport type SymbolKind = \"file\" | \"directory\" | \"module\" | \"class\" | \"interface\" | \"type-alias\" | \"enum\" | \"enum-member\" | \"function\" | \"method\" | \"constructor\" | \"property\" | \"variable\" | \"constant\" | \"type-parameter\" | \"keyword\" | \"text\";",
            },
            Declaration {
                name: "Underline",
                declaration: "export interface Underline {\n  /** Wavy, as under a diagnostic; otherwise straight. */\n  wavy: boolean;\n  color: ColorRole;\n}",
            },
            Declaration {
                name: "Value",
                declaration: "/** The value of a setting or of a command argument. */\nexport type Value =\n  | { tag: \"boolean\"; val: boolean }\n  | { tag: \"integer\"; val: number }\n  | { tag: \"number\"; val: number }\n  | { tag: \"text\"; val: string }\n  | { tag: \"texts\"; val: string[] };",
            },
        ],
    },
];

/// The points of the contract that only built-in plugins use: a third-party plugin that declares or calls one is
/// refused.
pub const BUILT_IN_ONLY: [&str; 13] = [
    "background-task",
    "download",
    "editor-view",
    "vcs-provider",
    "terminal-provider",
    "background-handler",
    "vcs-handler",
    "terminal-handler",
    "background",
    "downloads",
    "native-views",
    "vcs",
    "plugins",
];
