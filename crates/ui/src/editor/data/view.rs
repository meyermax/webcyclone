//! The bar over a file whose schema is not on this computer (L3, docs/decisions/0207): the person lets it come from the
//! network, for this file or for all of them, or does not.

use rune::{Cursor, El, Tx, row, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{themes::ColorRole, values::Value},
    data_files::store::{ALWAYS, NETWORK, NEVER, host_of},
};

use super::words;
use crate::{
    editor::{Tab, code_view::settings},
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
}

/// The start of a frame: whether something about the schemas is news.
pub fn poll(s: &mut State) -> bool {
    let Some(project) = &s.project else {
        return false;
    };
    let own = &mut s.editor.parts.data;
    if !std::mem::replace(&mut own.is_connected, true) {
        project.data_files.connect(&s.bell);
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
    let bar = row()
        .key(BAR)
        .w_full()
        .h(28.)
        .px(6.)
        .gap(4.)
        .center_y()
        .child(
            text(words)
                .key("schema-says")
                .role("status")
                .truncate()
                .grow(1.)
                .min_w(0.)
                .color(color),
        )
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
    Some(bar)
}

fn download_it(s: &State, address: &str) {
    if let Some(schemas) = schemas(s) {
        schemas.download(address.to_owned());
    }
}
