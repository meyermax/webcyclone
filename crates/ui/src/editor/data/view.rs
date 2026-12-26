//! The bar over a file whose schema is not on this computer (L3, docs/decisions/0207): the person lets it come from the
//! network, for this file or for all of them, or does not.

use rune::{Cursor, El, Tx, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    SettingsLayer,
    api::{commands::Command, manifest::Contribution, themes::ColorRole, values::Value},
    data_files::{
        known,
        store::{ALWAYS, NETWORK, NEVER, SCHEMAS, host_of},
    },
};

use super::{envs::Envs, words};
use crate::{
    editor::{
        Tab,
        code_view::settings,
        menu::view::{List, open_list},
    },
    menus::{Item, Line},
    settings_window::{self, Page},
    shell::status_bar::SCHEMA_KEY,
    window::State,
};

pub const BAR: &str = "schema-bar";
pub const DOWNLOAD_ID: &str = "schema-download";
pub const ALWAYS_ID: &str = "schema-always";
pub const NEVER_ID: &str = "schema-never";
pub const HIDE_ID: &str = "schema-hide";

/// What the part keeps for the window.
#[derive(Default)]
pub struct InWindow {
    is_connected: bool,
    /// What was known of the schemas when the window was drawn.
    version: u64,
    /// The variables of the files `.env`, for the list of a code (L24).
    pub envs: Option<Envs>,
    /// The person wants to say something of the schemas that the list does not have.
    opens_the_page: bool,
}

/// The start of a frame: whether something about the schemas is news.
pub fn poll(s: &mut State, tx: &mut Tx) -> bool {
    if std::mem::take(&mut s.editor.parts.data.opens_the_page) {
        settings_window::open_at(s, Page::DATA_FILES, tx);
    }
    let Some(project) = &s.project else {
        return false;
    };
    let own = &mut s.editor.parts.data;
    if !std::mem::replace(&mut own.is_connected, true) {
        project.data_files.connect(&s.bell);
        own.envs = Some(project.data_files.envs.clone());
    }
    let version = project.data_files.schemas.version();
    std::mem::replace(&mut own.version, version) != version
}

fn schemas(s: &State) -> Option<&webcyclone_core::data_files::store::Schemas> {
    Some(&s.project.as_ref()?.data_files.schemas)
}

pub fn bar(s: &State, tab: &Tab) -> Option<El> {
    let (address, failed) = schemas(s)?.wanted(&tab.name)?;
    let look = &s.look;
    let button = |key: &'static str, title: String, pressed: Box<dyn Fn(&mut State)>| {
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
            .on_press(move |s: &mut State, _: &mut Tx| pressed(s))
            .child(text(title).color(look.accent()).a11y_hidden())
    };
    let words = match &failed {
        Some(reason) => words::of_a_reason(reason),
        None => t!("editor.data.schema.not_here").into_owned(),
    };
    // Words longer than the window are cut: whole they are under the pointer.
    let help = match &failed {
        Some(_) => words.clone(),
        None => t!("editor.data.schema.not_here_help").into_owned(),
    };
    let color = match failed {
        Some(_) => look.color(ColorRole::Error),
        None => look.muted(),
    };
    let host = host_of(&address);
    let download = t!("editor.data.schema.download", host = host).into_owned();
    let always = t!("editor.data.schema.always").into_owned();
    let never = t!("editor.data.schema.never").into_owned();
    let hide = t!("editor.data.schema.hide").into_owned();
    let (of_one, of_all, path) = (address.clone(), address.clone(), tab.name.clone());
    let buttons = row()
        .key("schema-buttons")
        .gap(4.)
        .center_y()
        .child(button(
            DOWNLOAD_ID,
            download,
            Box::new(move |s| download_it(s, &of_one)),
        ))
        .child(button(
            ALWAYS_ID,
            always,
            Box::new(move |s| {
                settings::set(s, NETWORK, Value::Text(ALWAYS.into()));
                download_it(s, &of_all);
            }),
        ))
        .child(button(
            NEVER_ID,
            never,
            Box::new(|s| settings::set(s, NETWORK, Value::Text(NEVER.into()))),
        ))
        .child(button(
            HIDE_ID,
            hide,
            Box::new(move |s| {
                if let Some(schemas) = schemas(s) {
                    schemas.put_off(&path);
                }
            }),
        ));
    // Where the window is narrow the buttons go under the words: both are whole. The words do not grow, or their own width
    // would not count and nothing would go to the next line.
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
            text(words)
                .key("schema-says")
                .role("status")
                .help(help)
                .truncate()
                .max_w_full()
                .min_w(0.)
                .shrink()
                .color(color),
        )
        .child(el().grow(1.))
        .child(buttons);
    Some(bar)
}

fn download_it(s: &State, address: &str) {
    if let Some(schemas) = schemas(s) {
        schemas.download(address.to_owned());
    }
}

/// The list of the schemas for the file in front (L22, LG-063).
pub const CHOOSE: &str = "editor.choose-json-schema";
/// The rows of the list that are no addresses.
const BY_THE_NAME: &str = "by-the-name";
const NO_SCHEMA: &str = "no-schema";
const OTHERS: &str = "others";
const SCHEMA: &str = "schema-";

pub fn command() -> Contribution {
    Command {
        id: CHOOSE.into(),
        title_key: "editor.data.mapping.choose".into(),
        condition: None,
        parameters: Vec::new(),
    }
    .into()
}

/// What the status bar says of the schema of the file in front, and the words about it; `None`: it is no file of data.
pub fn status(s: &State) -> Option<(String, String)> {
    let tab = s.editor.front()?;
    if !matches!(tab.language.as_str(), "json" | "jsonc" | "yaml") {
        return None;
    }
    let schema = schemas(s)?.of_an_open_file(&tab.name);
    let Some((address, is_here)) = schema else {
        let none = t!("editor.data.mapping.none").into_owned();
        return Some((none, t!("editor.data.mapping.tooltip").into_owned()));
    };
    let tooltip = match is_here {
        true => t!("editor.data.mapping.tooltip"),
        false => t!("editor.data.mapping.tooltip_not_here"),
    };
    Some((known::short(&address).to_owned(), tooltip.into_owned()))
}

/// Opens the list; `false`: there is no file of data in front.
pub fn choose(s: &mut State) -> bool {
    if status(s).is_none() {
        return false;
    }
    let front = s.editor.front().map(|tab| tab.name.clone());
    let Some(name) = front else {
        return false;
    };
    let Some(schemas) = schemas(s) else {
        return false;
    };
    let now = schemas.of_an_open_file(&name).map(|(address, _)| address);
    let lines = schemas.of_the_person();
    let is_of_the_person = known::mapped(&lines, &name);
    let row = |id: String, title: String, is_now: bool| {
        Line::Item(Item {
            detail: is_now.then(|| t!("editor.kinds.lists.now").into_owned()),
            ..Item::new(id, title)
        })
    };
    let by_the_name = t!("editor.data.mapping.by_the_name").into_owned();
    let none = t!("editor.data.mapping.none").into_owned();
    let mut rows = vec![
        row(BY_THE_NAME.into(), by_the_name, is_of_the_person.is_none()),
        row(
            NO_SCHEMA.into(),
            none,
            is_of_the_person == Some(known::NONE),
        ),
        Line::Separator,
    ];
    let known = known::names().map(|(title, address)| {
        let is_now = now.as_deref() == Some(address.as_str());
        row(format!("{SCHEMA}{address}"), title, is_now)
    });
    rows.extend(known);
    let others = t!("editor.data.mapping.others").into_owned();
    rows.extend([Line::Separator, row(OTHERS.into(), others, false)]);
    open_list(
        s,
        List {
            lines: rows,
            line: 0,
            over: Some(SCHEMA_KEY),
            chosen: Some(chosen),
        },
    );
    true
}

/// A row of the list: the schema is the one of this file from now on, for everybody who works on the project.
fn chosen(s: &mut State, row: &str) -> bool {
    let address = match row {
        BY_THE_NAME => None,
        NO_SCHEMA => Some(known::NONE),
        OTHERS => {
            s.editor.parts.data.opens_the_page = true;
            return true;
        }
        row => match row.strip_prefix(SCHEMA) {
            Some(address) => Some(address),
            None => return false,
        },
    };
    let front = s.editor.front().map(|tab| tab.name.clone());
    let lines = schemas(s).map(|schemas| schemas.of_the_person());
    let (Some(name), Some(lines), Some(project)) = (front, lines, &s.project) else {
        return false;
    };
    let lines = known::mapped_with(&lines, &name, address);
    let set = project
        .settings
        .set(SettingsLayer::Project, SCHEMAS, Value::Texts(lines));
    match set {
        Ok(call) => call.detach(),
        Err(error) => project.messages.command_failed(error),
    }
    true
}
