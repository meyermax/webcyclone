//! What the person has set in VS Code, or in an editor made of it, as settings of the program (U53, UI-12,
//! docs/decisions/0192). Its file is only read. What the file does not name is not taken: the standard of the other editor
//! is no choice of the person.

use std::{
    fs, io,
    ops::RangeInclusive,
    path::{Path, PathBuf},
};

use rune::rune_json::{self, Value as Json};
use webcyclone_core::api::values::Value;

use crate::schemes::nearest_zoom;

/// The directories of the editors, in the one where the system keeps the settings of programs, and their names.
const PROGRAMS: [(&str, &str); 5] = [
    ("Code", "VS Code"),
    ("Code - Insiders", "VS Code Insiders"),
    ("VSCodium", "VSCodium"),
    ("Cursor", "Cursor"),
    ("Windsurf", "Windsurf"),
];
/// A longer file is something else.
const LONGEST: u64 = 4 * 1024 * 1024;

/// Where an editor keeps the settings of the person.
#[derive(Clone, Debug)]
pub struct Place {
    pub program: &'static str,
    pub file: PathBuf,
}

/// Where the editors of this computer would have them. A test has only the places it makes.
pub fn places() -> Vec<Place> {
    if cfg!(test) {
        return Vec::new();
    }
    let variable = |name: &str| {
        let value = std::env::var_os(name).filter(|value| !value.is_empty());
        value.map(PathBuf::from)
    };
    let home = || variable("HOME");
    let directory = if cfg!(target_os = "macos") {
        home().map(|home| home.join("Library/Application Support"))
    } else if cfg!(windows) {
        variable("APPDATA")
    } else {
        variable("XDG_CONFIG_HOME").or_else(|| home().map(|home| home.join(".config")))
    };
    directory.map_or_else(Vec::new, |directory| places_in(&directory))
}

pub fn places_in(directory: &Path) -> Vec<Place> {
    let places = PROGRAMS.map(|(folder, program)| Place {
        program,
        file: directory.join(folder).join("User/settings.json"),
    });
    places.into()
}

/// What one of the editors has.
#[derive(Clone, Debug, PartialEq)]
pub struct Theirs {
    pub program: &'static str,
    pub file: PathBuf,
    /// The keys with their values. A key may be there more than once: the first value that it takes counts.
    pub values: Vec<(&'static str, Value)>,
}

/// Why there is nothing to take.
#[derive(Debug)]
pub enum Refusal {
    /// None of the editors has settings here.
    Nothing,
    NotRead(PathBuf, String),
}

/// Reads the settings of the editor whose file was changed last: the one the person works in.
pub fn read(places: &[Place]) -> Result<Theirs, Refusal> {
    let there = places.iter().filter_map(|place| {
        let changed = fs::metadata(&place.file).ok()?.modified().ok()?;
        Some((changed, place))
    });
    let last = there.max_by_key(|(changed, _)| *changed);
    let (_, place) = last.ok_or(Refusal::Nothing)?;
    let not_read = |reason: String| Refusal::NotRead(place.file.clone(), reason);
    let text = text_of(&place.file).map_err(|error| not_read(error.to_string()))?;
    let settings = parse(&text).map_err(|error| not_read(error.to_string()))?;
    Ok(Theirs {
        program: place.program,
        file: place.file.clone(),
        values: values(&settings),
    })
}

fn text_of(file: &Path) -> io::Result<String> {
    if fs::metadata(file)?.len() > LONGEST {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    fs::read_to_string(file)
}

fn parse(text: &str) -> Result<Json, rune_json::JsonError> {
    let text = without_comments(text.trim_start_matches('\u{feff}'));
    match text.trim().is_empty() {
        true => Ok(Json::Object(Vec::new())),
        false => rune_json::parse_owned(&text),
    }
}

/// The text without what the editors allow in it and JSON does not: comments, and a comma after the last item.
fn without_comments(text: &str) -> String {
    let mut plain = String::with_capacity(text.len());
    let mut signs = text.chars().peekable();
    while let Some(sign) = signs.next() {
        match (sign, signs.peek()) {
            ('"', _) => {
                plain.push(sign);
                while let Some(sign) = signs.next() {
                    plain.push(sign);
                    match sign {
                        '\\' => plain.extend(signs.next()),
                        '"' => break,
                        _ => {}
                    }
                }
            }
            ('/', Some('/')) => {
                while signs.peek().is_some_and(|sign| *sign != '\n') {
                    signs.next();
                }
            }
            ('/', Some('*')) => {
                signs.next();
                let mut before = ' ';
                for sign in signs.by_ref() {
                    if (before, sign) == ('*', '/') {
                        break;
                    }
                    before = sign;
                }
            }
            ('}' | ']', _) => {
                let end = plain.trim_end().len();
                if plain[..end].ends_with(',') {
                    plain.truncate(end - 1);
                }
                plain.push(sign);
            }
            _ => plain.push(sign),
        }
    }
    plain
}

/// What a word of the other editor is here.
#[derive(Clone, Copy)]
enum Is {
    On,
    Off,
    Text(&'static str),
}

/// The words of a setting there with what they are here.
type Words = &'static [(&'static str, Is)];

/// Any other word.
const ANY: &str = "*";
/// On and off are the same there and here.
const SAME: Words = &[("true", Is::On), ("false", Is::Off)];
/// Everything but `never` or `off` is on.
const UNLESS_OFF: Words = &[
    ("never", Is::Off),
    ("off", Is::Off),
    ("false", Is::Off),
    (ANY, Is::On),
];

/// The settings that have a few values: the key there, the one here and what its words are.
const WORDS: &[(&str, &str, Words)] = &[
    ("editor.fontLigatures", "editor.ligatures", SAME),
    (
        "editor.mouseWheelZoom",
        "editor.wheel-changes-font-size",
        SAME,
    ),
    ("editor.detectIndentation", "editor.detect-indents", SAME),
    (
        "editor.insertSpaces",
        "editor.indent-with-tabs",
        &[("true", Is::Off), ("false", Is::On)],
    ),
    ("editor.wordWrap", "editor.soft-wrap", UNLESS_OFF),
    (
        "editor.lineNumbers",
        "editor.line-numbers",
        &[
            ("on", Is::Text("absolute")),
            ("interval", Is::Text("absolute")),
            ("relative", Is::Text("relative")),
            ("off", Is::Text("hidden")),
        ],
    ),
    (
        "editor.renderWhitespace",
        "editor.show-whitespaces",
        &[("none", Is::Off), (ANY, Is::On)],
    ),
    (
        "editor.renderWhitespace",
        "editor.whitespaces-leading",
        &[
            ("all", Is::On),
            ("boundary", Is::On),
            ("trailing", Is::Off),
            ("selection", Is::Off),
        ],
    ),
    (
        "editor.renderWhitespace",
        "editor.whitespaces-inner",
        &[
            ("all", Is::On),
            ("boundary", Is::Off),
            ("trailing", Is::Off),
            ("selection", Is::Off),
        ],
    ),
    (
        "editor.renderWhitespace",
        "editor.whitespaces-trailing",
        &[
            ("all", Is::On),
            ("boundary", Is::On),
            ("trailing", Is::On),
            ("selection", Is::Off),
        ],
    ),
    (
        "editor.renderWhitespace",
        "editor.whitespaces-selected",
        &[("selection", Is::On)],
    ),
    ("editor.guides.indentation", "editor.indent-guides", SAME),
    ("editor.stickyScroll.enabled", "editor.sticky-lines", SAME),
    (
        "breadcrumbs.enabled",
        "editor.breadcrumbs",
        &[("true", Is::Text("top")), ("false", Is::Text("hidden"))],
    ),
    ("editor.codeLens", "editor.code-lens", SAME),
    (
        "editor.autoClosingBrackets",
        "editor.pair-brackets",
        UNLESS_OFF,
    ),
    ("editor.autoClosingQuotes", "editor.pair-quotes", UNLESS_OFF),
    (
        "editor.autoSurround",
        "editor.surround-selection",
        UNLESS_OFF,
    ),
    (
        "editor.occurrencesHighlight",
        "editor.highlight-usages",
        UNLESS_OFF,
    ),
    (
        "editor.selectionHighlight",
        "editor.highlight-selected-text",
        SAME,
    ),
    (
        "editor.hover.enabled",
        "editor.documentation-on-mouse-move",
        UNLESS_OFF,
    ),
    (
        "editor.parameterHints.enabled",
        "editor.parameter-info-while-typing",
        SAME,
    ),
    (
        "editor.quickSuggestions",
        "editor.complete-while-typing",
        SAME,
    ),
    (
        "editor.emptySelectionClipboard",
        "editor.copy-line-without-selection",
        SAME,
    ),
    ("editor.formatOnSave", "editor.format-on-save", SAME),
    (
        "editor.formatOnPaste",
        "editor.reformat-on-paste",
        &[("true", Is::Text("reformat-block"))],
    ),
    ("files.autoSave", "editor.autosave", UNLESS_OFF),
    (
        "files.trimTrailingWhitespace",
        "editor.strip-trailing-spaces",
        &[("true", Is::Text("all-lines")), ("false", Is::Text("none"))],
    ),
    ("files.insertFinalNewline", "editor.final-newline", SAME),
    (
        "files.trimFinalNewlines",
        "editor.remove-trailing-blank-lines",
        SAME,
    ),
    (
        "workbench.editor.enablePreview",
        "editor.tabs-preview",
        SAME,
    ),
    ("workbench.statusBar.visible", "ui.status-bar", SAME),
    (
        "terminal.integrated.macOptionIsMeta",
        "terminal.option-as-meta",
        SAME,
    ),
    (
        "typescript.preferences.preferTypeOnlyAutoImports",
        "lsp.import-types",
        SAME,
    ),
    (
        "typescript.preferences.importModuleSpecifier",
        "lsp.import-paths",
        &[
            ("shortest", Is::Text("shortest")),
            ("relative", Is::Text("relative")),
            ("non-relative", Is::Text("non-relative")),
            ("project-relative", Is::Text("project-relative")),
        ],
    ),
    (
        "typescript.preferences.importModuleSpecifierEnding",
        "lsp.import-endings",
        &[
            ("auto", Is::Text("auto")),
            ("minimal", Is::Text("minimal")),
            ("index", Is::Text("index")),
            ("js", Is::Text("js")),
        ],
    ),
];

/// The settings that are a number, with the ones they take here, and the whole ones.
const NUMBERS: &[(&str, &str, RangeInclusive<f64>)] = &[
    ("editor.fontSize", "editor.font-size", 6. ..=72.),
    ("editor.tabSize", "editor.indent-size", 1. ..=16.),
    (
        "terminal.integrated.fontSize",
        "terminal.font-size",
        6. ..=72.,
    ),
];
const WHOLE: &[(&str, &str, RangeInclusive<i64>)] = &[
    (
        "editor.stickyScroll.maxLineCount",
        "editor.sticky-lines-limit",
        1..=20,
    ),
    (
        "editor.hover.delay",
        "editor.documentation-delay",
        0..=10_000,
    ),
];
/// The settings that are a list of fonts.
const FONTS: &[(&str, &str)] = &[
    ("editor.fontFamily", "editor.font-family"),
    ("terminal.integrated.fontFamily", "terminal.font-family"),
];

/// The settings of the file as they are here.
fn values(settings: &Json) -> Vec<(&'static str, Value)> {
    let mut found = Vec::new();
    for (theirs, ours, words) in WORDS {
        let word = match settings.get(theirs) {
            Some(Json::Bool(is_on)) => is_on.to_string(),
            Some(Json::String(word)) => word.clone(),
            _ => continue,
        };
        let is = words.iter().find(|(its, _)| [&word, ANY].contains(its));
        let value = is.map(|(_, is)| match is {
            Is::On => Value::Boolean(true),
            Is::Off => Value::Boolean(false),
            Is::Text(text) => Value::Text((*text).to_owned()),
        });
        found.extend(value.map(|value| (*ours, value)));
    }
    for (theirs, ours, takes) in NUMBERS {
        let number = settings.get(theirs).and_then(Json::as_f64);
        let number = number.filter(|number| takes.contains(number));
        found.extend(number.map(|number| (*ours, Value::Number(number))));
    }
    for (theirs, ours, takes) in WHOLE {
        let number = settings.get(theirs).and_then(Json::as_i64);
        let number = number.filter(|number| takes.contains(number));
        found.extend(number.map(|number| (*ours, Value::Integer(number))));
    }
    for (theirs, ours) in FONTS {
        let fonts = settings.get(theirs).and_then(Json::as_str);
        let fonts = fonts.into_iter().flat_map(|fonts| fonts.split(','));
        let fonts = fonts.map(|font| font.trim().trim_matches(['"', '\'']));
        // The last of the list is any font of the kind.
        let fonts = fonts.filter(|font| !["", "monospace"].contains(font));
        found.extend(fonts.map(|font| (*ours, Value::Text(font.to_owned()))));
    }
    let others = [
        ("ui.theme", theme(settings)),
        ("ui.zoom", zoom(settings)),
        ("editor.soft-wrap-files", wraps(settings)),
        ("editor.visual-guides", guides(settings)),
        ("editor.tabs-limit", limit(settings)),
        (
            "editor.optimize-imports-on-save",
            on_save(settings, &["source.organizeImports"]),
        ),
        (
            "editor.fix-on-save",
            on_save(settings, &["source.fixAll.eslint", "source.fixAll"]),
        ),
        ("editor.complete-while-typing", suggestions(settings)),
    ];
    let others = others.into_iter();
    found.extend(others.filter_map(|(ours, value)| Some((ours, value?))));
    found
}

/// The theme of the program that is the nearest to theirs by its name; `None`: the name does not say what it is like.
fn theme(settings: &Json) -> Option<Value> {
    let follows = settings.get("window.autoDetectColorScheme");
    if follows.and_then(Json::as_bool) == Some(true) {
        return Some(Value::Text(String::new()));
    }
    let name = settings.get("workbench.colorTheme")?.as_str()?;
    let name = name.to_lowercase();
    let is = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let theme = if is(&["light"]) {
        "themes.light"
    } else if is(&["high contrast"]) {
        "themes.high-contrast"
    } else if is(&["dark", "night", "black", "monokai", "dracula", "nord"]) {
        "themes.dark"
    } else {
        return None;
    };
    Some(Value::Text(theme.to_owned()))
}

/// A level there is a fifth larger than the one before.
fn zoom(settings: &Json) -> Option<Value> {
    let level = settings.get("window.zoomLevel")?.as_f64()?;
    Some(Value::Integer(nearest_zoom(100. * 1.2_f64.powf(level))))
}

/// There the wraps are of every file, here of the ones with a mask.
fn wraps(settings: &Json) -> Option<Value> {
    let is_on = settings.get("editor.wordWrap")?.as_str()? != "off";
    is_on.then(|| Value::Texts(vec!["*".to_owned()]))
}

/// The columns, some of them with a color.
fn guides(settings: &Json) -> Option<Value> {
    let rulers = settings.get("editor.rulers")?.as_array()?;
    let columns = rulers.iter().filter_map(|ruler| {
        let column = ruler.get("column").unwrap_or(ruler).as_i64()?;
        Some(column.to_string())
    });
    Some(Value::Texts(columns.collect()))
}

/// How many tabs stay open; 0 is all of them.
fn limit(settings: &Json) -> Option<Value> {
    let count = match settings.get("workbench.editor.limit.enabled")?.as_bool()? {
        true => settings.get("workbench.editor.limit.value")?.as_i64()?,
        false => 0,
    };
    Some(Value::Integer(count))
}

/// Whether a save does an action, by the names it may have; the first one that is told counts.
fn on_save(settings: &Json, names: &[&str]) -> Option<Value> {
    let actions = settings.get("editor.codeActionsOnSave")?;
    let is_on = match actions.as_array() {
        Some(actions) => {
            let mut actions = actions.iter().filter_map(Json::as_str);
            // The others are not told of.
            actions.find(|action| names.contains(action))?;
            true
        }
        None => match names.iter().find_map(|name| actions.get(*name))? {
            Json::Bool(is_on) => *is_on,
            action => action.as_str()? != "never",
        },
    };
    Some(Value::Boolean(is_on))
}

/// The list of names while a person types, when it is told for the code, the comments and the texts apart.
fn suggestions(settings: &Json) -> Option<Value> {
    let is_on = match settings.get("editor.quickSuggestions")?.get("other")? {
        Json::Bool(is_on) => *is_on,
        word => word.as_str()? != "off",
    };
    Some(Value::Boolean(is_on))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Vec<(&'static str, Value)> {
        values(&parse(text).unwrap())
    }

    fn text(value: &str) -> Value {
        Value::Text(value.to_owned())
    }

    /// U53, UI-12: the file has comments and commas JSON has no place for; what looks like them in a text stays.
    #[test]
    fn u53_ui12_the_file_is_read_with_its_comments() {
        let found = of(
            "\u{feff}// mine\n{\n  /* the // size */ \"editor.fontSize\": 15, // points\n  \
             \"editor.fontFamily\": \"A//B, /*C*/, \\\"D,\\\"\",\n  \
             \"editor.rulers\": [80, 120,\n  ], /* ** */\n}\n",
        );
        assert_eq!(
            found,
            [
                ("editor.font-size", Value::Number(15.)),
                ("editor.font-family", text("A//B")),
                ("editor.font-family", text("/*C*/")),
                ("editor.font-family", text("D")),
                (
                    "editor.visual-guides",
                    Value::Texts(vec!["80".into(), "120".into()])
                ),
            ]
        );
        assert_eq!(of(""), []);
        assert_eq!(of("// nothing yet\n"), []);
        assert!(parse("{\"a\": }").is_err());
    }

    /// U53, UI-12: what a word there is here. A word nobody knows and a value of another kind are left out.
    #[test]
    fn u53_ui12_the_values_are_the_ones_of_the_program() {
        for (theirs, ours) in [
            (
                "\"editor.insertSpaces\": false",
                vec![("editor.indent-with-tabs", Value::Boolean(true))],
            ),
            (
                "\"editor.wordWrap\": \"bounded\"",
                vec![
                    ("editor.soft-wrap", Value::Boolean(true)),
                    ("editor.soft-wrap-files", Value::Texts(vec!["*".into()])),
                ],
            ),
            (
                "\"editor.wordWrap\": \"off\"",
                vec![("editor.soft-wrap", Value::Boolean(false))],
            ),
            (
                "\"editor.lineNumbers\": \"off\"",
                vec![("editor.line-numbers", text("hidden"))],
            ),
            ("\"editor.lineNumbers\": \"odd\"", vec![]),
            ("\"editor.lineNumbers\": 5", vec![]),
            (
                "\"editor.renderWhitespace\": \"selection\"",
                vec![
                    ("editor.show-whitespaces", Value::Boolean(true)),
                    ("editor.whitespaces-leading", Value::Boolean(false)),
                    ("editor.whitespaces-inner", Value::Boolean(false)),
                    ("editor.whitespaces-trailing", Value::Boolean(false)),
                    ("editor.whitespaces-selected", Value::Boolean(true)),
                ],
            ),
            (
                "\"files.autoSave\": \"afterDelay\"",
                vec![("editor.autosave", Value::Boolean(true))],
            ),
            (
                "\"window.zoomLevel\": 1",
                vec![("ui.zoom", Value::Integer(125))],
            ),
            (
                "\"window.zoomLevel\": -20",
                vec![("ui.zoom", Value::Integer(70))],
            ),
            (
                "\"editor.rulers\": [{\"column\": 90, \"color\": \"#fff\"}]",
                vec![("editor.visual-guides", Value::Texts(vec!["90".into()]))],
            ),
            (
                "\"workbench.editor.limit.enabled\": true, \"workbench.editor.limit.value\": 7",
                vec![("editor.tabs-limit", Value::Integer(7))],
            ),
            ("\"workbench.editor.limit.value\": 7", vec![]),
            ("\"editor.fontSize\": 100", vec![]),
            ("\"editor.hover.delay\": -1", vec![]),
            (
                "\"editor.hover.delay\": 300",
                vec![("editor.documentation-delay", Value::Integer(300))],
            ),
            (
                "\"workbench.editor.limit.enabled\": false",
                vec![("editor.tabs-limit", Value::Integer(0))],
            ),
            (
                "\"editor.codeActionsOnSave\": {\"source.organizeImports\": \"explicit\"}",
                vec![("editor.optimize-imports-on-save", Value::Boolean(true))],
            ),
            (
                "\"editor.codeActionsOnSave\": {\"source.organizeImports\": \"never\"}",
                vec![("editor.optimize-imports-on-save", Value::Boolean(false))],
            ),
            (
                "\"editor.codeActionsOnSave\": [\"source.organizeImports\"]",
                vec![("editor.optimize-imports-on-save", Value::Boolean(true))],
            ),
            (
                "\"editor.codeActionsOnSave\": {\"source.fixAll\": true}",
                vec![("editor.fix-on-save", Value::Boolean(true))],
            ),
            (
                "\"editor.codeActionsOnSave\": {\"source.fixAll\": true, \"source.fixAll.eslint\": \"never\"}",
                vec![("editor.fix-on-save", Value::Boolean(false))],
            ),
            (
                "\"editor.codeActionsOnSave\": {\"source.sortImports\": true}",
                vec![],
            ),
            (
                "\"editor.quickSuggestions\": {\"other\": \"off\", \"comments\": \"on\"}",
                vec![("editor.complete-while-typing", Value::Boolean(false))],
            ),
            (
                "\"editor.quickSuggestions\": false",
                vec![("editor.complete-while-typing", Value::Boolean(false))],
            ),
        ] {
            assert_eq!(of(&format!("{{{theirs}}}")), ours, "{theirs}");
        }
        for (theirs, ours) in [
            ("Default Dark Modern", Some("themes.dark")),
            ("Default Light+", Some("themes.light")),
            ("Default High Contrast", Some("themes.high-contrast")),
            ("Default High Contrast Light", Some("themes.light")),
            ("Tokyo Night", Some("themes.dark")),
            ("Solarized", None),
        ] {
            let found = of(&format!("{{\"workbench.colorTheme\": \"{theirs}\"}}"));
            let ours = ours.map(|ours| ("ui.theme", text(ours)));
            assert_eq!(found, Vec::from_iter(ours), "{theirs}");
        }
        let follows =
            "{\"window.autoDetectColorScheme\": true, \"workbench.colorTheme\": \"Dark\"}";
        assert_eq!(of(follows), [("ui.theme", text(""))]);
    }

    /// U53, UI-12: every setting that is taken is one of the program.
    #[test]
    fn u53_ui12_every_setting_has_a_name() {
        let words = WORDS.iter().map(|(_, ours, _)| *ours);
        let numbers = NUMBERS.iter().map(|(_, ours, _)| *ours);
        let whole = WHOLE.iter().map(|(_, ours, _)| *ours);
        let fonts = FONTS.iter().map(|(_, ours)| *ours);
        for key in words.chain(numbers).chain(whole).chain(fonts) {
            assert!(
                crate::settings_window::names::name_of(key).is_some(),
                "{key}"
            );
        }
    }

    /// U53, UI-12: the settings are the ones of the editor that was used last; a file that cannot be read says why.
    #[test]
    fn u53_ui12_the_editor_used_last_counts() {
        let directory = tempfile::tempdir().unwrap();
        let places = places_in(directory.path());
        assert!(matches!(read(&places), Err(Refusal::Nothing)));
        let write = |place: &Place, text: &str, changed: u64| {
            fs::create_dir_all(place.file.parent().unwrap()).unwrap();
            fs::write(&place.file, text).unwrap();
            let file = fs::File::options().write(true).open(&place.file).unwrap();
            let changed = std::time::UNIX_EPOCH + std::time::Duration::from_secs(changed);
            file.set_modified(changed).unwrap();
        };
        write(&places[3], "{\"editor.fontSize\": 11}", 2_000);
        write(&places[0], "{\"editor.fontSize\": 12}", 1_000);
        let found = read(&places).unwrap();
        assert_eq!(found.program, "Cursor");
        assert_eq!(found.file, places[3].file);
        assert_eq!(found.values, [("editor.font-size", Value::Number(11.))]);
        write(&places[1], "{", 3_000);
        let Err(Refusal::NotRead(file, _)) = read(&places) else {
            panic!("it is no JSON");
        };
        assert_eq!(file, places[1].file);
    }
}
