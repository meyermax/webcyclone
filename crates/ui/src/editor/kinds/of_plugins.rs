//! The files that a language of the program has and a plugin of the person wants too (L14, PL-11, SEC-1, docs/decisions/0207,
//! 0215). A plugin takes no file by being there: the bar over such a file asks once, the page Editor | File Types has the
//! answers and changes them. Which plugin it is stands beside the words, for the name of its language is its own.

use rune::{Cursor, El, TextStyle, Tx, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    Contested, Registry, SettingsLayer,
    api::{
        languages::Language,
        settings::{Setting, Settings as _},
        themes::ColorRole,
        values::{Value, ValueKind},
    },
    name_fits,
};
use webcyclone_view_api::Says as _;

use super::types;
use crate::{
    editor::{Tab, grammars},
    tool_windows::view::check_box,
    window::State,
};

/// `acme.toml/toml = plugin, acme.yaml/yaml = program`: who has the files of a language that both have.
pub const SETTING: &str = "editor.files-of-plugins";
const PLUGIN: &str = "plugin";
const PROGRAM: &str = "program";

pub const BAR: &str = "plugin-files-bar";
pub const GIVE_ID: &str = "plugin-files-give";
pub const KEEP_ID: &str = "plugin-files-keep";

/// The line of a language of a plugin on the page, a switch.
pub fn line_key(plugin: &str, language: &str) -> String {
    format!("plugin-files-{plugin}-{language}")
}

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    /// The answers the registry knows of.
    setting: Option<String>,
}

fn id_of(contested: &Contested) -> String {
    format!("{}/{}", contested.plugin, contested.language)
}

/// The answers of the person; the settings of a project do not answer for them.
fn setting(s: &State) -> String {
    let settings = s.project.as_ref().map(|project| &project.settings);
    match settings.and_then(|settings| settings.value_in(SettingsLayer::User, SETTING)) {
        Some(Value::Text(answers)) => answers,
        _ => String::new(),
    }
}

/// The start of a frame: an answer has its effect on the open files too. Whether there is another one.
pub fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let setting = setting(s);
    if s.editor.parts.kinds.of_plugins.setting.as_ref() == Some(&setting) {
        return false;
    }
    let given = types::pairs(&setting).filter(|(_, who)| *who == PLUGIN);
    let given = given.filter_map(|(id, _)| {
        let (plugin, language) = id.split_once('/')?;
        Some((plugin.to_owned(), language.to_owned()))
    });
    project.registry.give_the_files_to(given.collect());
    s.editor.parts.kinds.of_plugins.setting = Some(setting);
    grammars::the_languages_are_others(&mut s.editor, project);
    true
}

/// The answer goes to the settings of the person, whatever a project says.
fn answer(s: &mut State, of: &str, who: &str) {
    let answers = Value::Text(types::with(&setting(s), of, Some(who)));
    let Some(project) = &s.project else {
        return;
    };
    match project.settings.set(SettingsLayer::User, SETTING, answers) {
        Ok(call) => call.detach(),
        Err(error) => project.messages.command_failed(error),
    }
}

/// The language of the plugin that wants a file and has no answer yet.
fn asks_for(s: &State, tab: &Tab) -> Option<Contested> {
    let registry = &s.project.as_ref()?.registry;
    let is_chosen = s.editor.parts.kinds.chosen.of(&tab.name).is_some()
        || types::is_associated(&s.editor, &tab.name);
    if is_chosen {
        return None;
    }
    let name = tab
        .name
        .rsplit('/')
        .next()
        .unwrap_or(&tab.name)
        .to_lowercase();
    let answers = setting(s);
    let contested = registry.contested_languages().into_iter();
    let mut open = contested.filter(|contested| {
        let id = id_of(contested);
        types::pairs(&answers).all(|(known, _)| known != id)
    });
    open.find(|contested| {
        let mut names = contested.names.iter();
        names.any(|pattern| name_fits(&pattern.to_lowercase(), &name))
    })
}

/// The names for a person: the one of the language of the plugin, the one of the plugin, the one of the language that has
/// the files now.
fn names_of(registry: &Registry, contested: &Contested) -> [String; 3] {
    let plugin = registry.plugin_name(&contested.plugin, "en");
    let all = registry.all::<Language>();
    let title = |plugin: Option<&str>, id: &str| {
        let mut own = all.iter().filter(|entry| entry.value.id == id);
        let entry = own.find(|entry| match plugin {
            Some(plugin) => entry.plugin.as_str() == plugin,
            None => !entry.plugin.as_str().contains('.'),
        });
        entry.map_or_else(
            || id.to_owned(),
            |entry| registry.text(entry.plugin.as_str(), &entry.value.name_key, "en"),
        )
    };
    let now = contested.of.first().map_or("", String::as_str);
    [
        title(Some(&contested.plugin), &contested.language),
        plugin.unwrap_or_else(|| contested.plugin.clone()),
        title(None, now),
    ]
}

pub fn bar(s: &State, tab: &Tab) -> Option<El> {
    let contested = asks_for(s, tab)?;
    let registry = &s.project.as_ref()?.registry;
    let look = &s.look;
    let [language, plugin, now] = names_of(registry, &contested);
    let words = t!(
        "editor.kinds.of_plugins.asks",
        plugin = plugin,
        id = contested.plugin,
        names = contested.names.join(", "),
        language = language
    )
    .into_owned();
    let id = id_of(&contested);
    let button = |key: &'static str, title: String, who: &'static str| {
        let id = id.clone();
        row()
            .key(key)
            .role("button")
            .label(title.clone())
            .h(22.)
            .shrink_by(0.)
            .px(8.)
            .center()
            .radius(4.)
            .hover(look.button_hover())
            .cursor(Cursor::Pointer)
            // The bar goes with the press: the person types on in the text.
            .keyboard_focus_only()
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| answer(s, &id, who))
            .child(text(title).color(look.accent()).a11y_hidden())
    };
    let keep = t!("editor.kinds.of_plugins.keep", language = now).into_owned();
    let give = t!("editor.kinds.of_plugins.give").into_owned();
    let buttons = row()
        .key("plugin-files-buttons")
        .gap(4.)
        .center_y()
        .child(button(KEEP_ID, keep, PROGRAM))
        .child(button(GIVE_ID, give, PLUGIN));
    // As the bar of a schema: in a narrow window the buttons go under the words.
    let bar = row()
        .key(BAR)
        .w_full()
        .min_h(28.)
        .py(3.)
        .px(6.)
        .gap(4.)
        .flex_wrap()
        .center_y()
        .child(
            text(words.clone())
                .key("plugin-files-says")
                .role("status")
                .help(words)
                .truncate()
                .max_w_full()
                .min_w(0.)
                .shrink()
                .color(look.color(ColorRole::Warning)),
        )
        .child(el().grow(1.))
        .child(buttons);
    Some(bar)
}

const BODY: TextStyle = TextStyle::new(13., 400.);
const SMALL: TextStyle = TextStyle::new(12., 400.);

/// On the page Editor | File Types: the languages of plugins that want files of the program, each with a switch; `None`:
/// there is none.
pub fn on_the_page(s: &State) -> Option<El> {
    let registry = &s.project.as_ref()?.registry;
    let contested = registry.contested_languages();
    if contested.is_empty() {
        return None;
    }
    let look = &s.look;
    let title = t!("editor.kinds.of_plugins.title").into_owned();
    let lines = contested.iter().map(|contested| {
        let [language, plugin, now] = names_of(registry, contested);
        let (id, is_given) = (id_of(contested), contested.is_given);
        let words = t!(
            "editor.kinds.of_plugins.line",
            language = language,
            plugin = plugin,
            id = contested.plugin
        );
        let names = contested.names.join(", ");
        let whose = match is_given {
            true => t!("editor.kinds.of_plugins.given", names = names),
            false => t!(
                "editor.kinds.of_plugins.kept",
                names = names,
                language = now
            ),
        };
        let pressed = move |s: &mut State, _: &mut Tx| {
            let who = if is_given { PROGRAM } else { PLUGIN };
            answer(s, &id, who);
        };
        row()
            .key(line_key(&contested.plugin, &contested.language))
            .role("checkbox")
            .says_checked(is_given)
            .label(words.clone().into_owned())
            .description(whose.clone().into_owned())
            .focusable(true)
            .press_on_return()
            .cursor(Cursor::Pointer)
            .on_press(pressed)
            .gap(8.)
            .py(3.)
            .center_y()
            .child(check_box(is_given, look).a11y_hidden())
            .child(
                col()
                    .min_w(0.)
                    .shrink()
                    .a11y_hidden()
                    .child(
                        text(words.into_owned())
                            .wrap()
                            .font(BODY)
                            .color(look.text()),
                    )
                    .child(
                        text(whose.into_owned())
                            .wrap()
                            .font(SMALL)
                            .color(look.muted()),
                    ),
            )
    });
    let list = col()
        .key("plugin-files")
        .role("list")
        .label(title.clone())
        .child(text(title).font(BODY).color(look.text()))
        .children(lines);
    Some(list)
}

/// The setting of the answers, for the manifest of the plugin.
pub(super) fn contribution() -> Setting {
    Setting {
        key: SETTING.into(),
        kind: ValueKind::Text,
        default: Value::Text(String::new()),
        description_key: "editor.kinds.settings.files_of_plugins".into(),
        choices: Vec::new(),
        program: false,
    }
}
