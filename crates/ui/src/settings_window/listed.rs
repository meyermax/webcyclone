//! The settings and their pages for the lists over the window (U16): what Find Action looks among.

use std::borrow::Cow;

use rust_i18n::t;
use webcyclone_core::api::settings::Setting;

use super::{Page, names, pages};
use crate::project::Project;

/// A setting as a list shows it.
pub(crate) struct Listed {
    pub(crate) key: String,
    /// Its short name, or its description when it has none, as in the settings window.
    pub(crate) name: String,
    /// The pages it is on, from the outer one: `Settings > Editor > General`.
    pub(crate) place: String,
    /// What a query is looked for in, in lower case: the name, the description and the key.
    pub(crate) words: String,
}

pub(crate) struct ListedPage {
    pub(crate) page: Page,
    pub(crate) name: String,
    /// The pages it is inside of.
    pub(crate) place: String,
}

fn title(page: &Page, project: &Project) -> String {
    match page {
        Page::Own(_) => page.title().unwrap_or_default().into_owned(),
        Page::Plugin(plugin) => {
            let name = project.registry.plugin_name(plugin, "en");
            name.unwrap_or_else(|| plugin.clone())
        }
    }
}

/// The titles of pages after the one of the window.
fn way(of: &[Page], project: &Project) -> String {
    let titles = of.iter().map(|page| title(page, project));
    let window = t!("settings_window.title").into_owned();
    std::iter::once(window)
        .chain(titles)
        .collect::<Vec<_>>()
        .join(" > ")
}

/// Every setting there is.
pub(crate) fn settings(project: &Project) -> Vec<Listed> {
    let entries = project.registry.all::<Setting>().into_iter();
    let entries = entries.filter(|entry| !pages::is_of_the_page(&entry.value.key));
    let listed = entries.map(|entry| {
        let (plugin, setting) = (entry.plugin.as_str(), &entry.value);
        let says = project
            .registry
            .text(plugin, &setting.description_key, "en");
        let place = pages::place_of(&setting.key);
        let short = place.as_ref().and_then(|_| names::name_of(&setting.key));
        let page = place.map_or_else(|| Page::Plugin(plugin.to_owned()), |place| place.page);
        let mut of = page.parents();
        of.push(page);
        let name = short.map_or_else(|| says.clone(), Cow::into_owned);
        Listed {
            words: format!("{name} {says} {}", setting.key).to_lowercase(),
            place: way(&of, project),
            key: setting.key.clone(),
            name,
        }
    });
    listed.collect()
}

/// Every page with something on it.
pub(crate) fn pages(project: &Project) -> Vec<ListedPage> {
    let mut of = vec![Page::KEYMAP];
    let entries = project.registry.all::<Setting>().into_iter();
    for entry in entries {
        let place = pages::place_of(&entry.value.key);
        let plugin = || Page::Plugin(entry.plugin.to_string());
        let page = place.map_or_else(plugin, |place| place.page);
        for page in page.parents().into_iter().chain([page.clone()]) {
            if !of.contains(&page) {
                of.push(page);
            }
        }
    }
    let listed = of.into_iter().map(|page| ListedPage {
        name: title(&page, project),
        place: way(&page.parents(), project),
        page,
    });
    listed.collect()
}
