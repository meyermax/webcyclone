//! The page Trusted Locations of the settings window (U51, UI-181, docs/decisions/0192): what the person trusts, with a
//! button that takes it back, and the one that trusts a folder with every project in it. Only the person in the window has
//! them: no command does it, so neither a plugin nor an agent can (AG-5).

use rune::{El, FileDialogOptions, FileDialogResult, Tx, col, row, text};
use rust_i18n::t;
use webcyclone_core::{Trusted, api::themes::ColorRole};
use webcyclone_view_api::Look;

use super::{BODY, News, SMALL, is_too_wide};
use crate::{
    projects::welcome::small_button, shell::title_bar::home_relative, surface::Face,
    window::State as Window,
};

pub const PAGE_ID: &str = "trusted-locations";
/// The button that chooses a folder to trust.
pub const ADD_ID: &str = "trusted-locations-add";

/// The button that takes back the trust of the line of this number.
pub fn forget_key(at: usize) -> String {
    format!("trusted-locations-forget-{at}")
}

/// Whether the search of the settings finds the page: it has no settings with words of their own.
pub(crate) fn matches(query: &str) -> bool {
    let words = format!(
        "{} {}",
        t!("settings_pages.trusted_locations"),
        t!("trust.page")
    );
    let words = words.to_lowercase();
    let query = query.to_lowercase();
    let mut query = query.split_whitespace().peekable();
    query.peek().is_some() && query.all(|word| words.contains(word))
}

fn choose_a_folder(s: &mut Window, tx: &mut Tx) {
    s.projects.trust.refused = None;
    let options = FileDialogOptions {
        title: t!("trust.add").into_owned(),
        confirm_label: Some(t!("trust.add_confirm").into_owned()),
        ..FileDialogOptions::default()
    };
    tx.open_folder(options, |s: &mut Window, chosen, _tx| add(s, chosen));
}

/// Trusts the folder the person chose, by its real path; one that holds their home is not.
fn add(s: &mut Window, chosen: FileDialogResult) {
    let folder = match chosen {
        Ok(Some(folder)) => folder,
        Ok(None) => return,
        Err(error) => {
            s.projects.trust.refused = Some(error.to_string());
            return;
        }
    };
    let trust = &s.projects.trust;
    let (Some(project), Some(home)) = (s.project.clone(), trust.home.clone()) else {
        return;
    };
    let (news, bell) = (trust.news.0.clone(), s.bell.clone());
    project.runtime.clone().spawn(Box::pin(async move {
        let real = folder.canonicalize();
        let refused = match &real {
            Ok(real) if is_too_wide(real, &home) => {
                Some(t!("trust.too_wide", folder = home_relative(real)))
            }
            Ok(_) => None,
            Err(error) => Some(t!(
                "trust.not_read",
                folder = home_relative(&folder),
                reason = error
            )),
        };
        if let Some(refused) = refused {
            // The window may be gone.
            let _ = news.send(News::Refused(refused.into_owned())).await;
            bell.ring();
        } else if let Ok(real) = real
            && let Err(error) = project.trusting.trust(Trusted::Folder(real)).await
        {
            project.messages.command_failed(error);
        }
    }));
}

/// Takes the trust back: at once in every open window, in the file when the disk lets it.
fn forget(s: &mut Window, what: &Trusted, tx: &mut Tx) {
    let Some(project) = s.project.clone() else {
        return;
    };
    let what = what.clone();
    project.runtime.clone().spawn(Box::pin(async move {
        if let Err(error) = project.trusting.forget(what).await {
            project.messages.command_failed(error);
        }
    }));
    // The button goes with its line.
    tx.focus(ADD_ID, false);
}

/// The page.
pub(crate) fn view(s: &Window) -> El {
    let (look, trust) = (&s.look, &s.projects.trust);
    let said = |line: String| text(line).wrap().font(SMALL).color(look.muted());
    let lines = trust.listed.iter().enumerate();
    let lines = lines.map(|(at, what)| line(s, at, what, look));
    let nothing = trust.listed.is_empty();
    let nothing = nothing.then(|| said(t!("trust.nothing").into_owned()));
    col()
        .key(PAGE_ID)
        .gap(12.)
        .child(said(t!("trust.page").into_owned()))
        .child(
            col()
                .role("list")
                .label(t!("settings_pages.trusted_locations").into_owned())
                .children(lines)
                .children(nothing),
        )
        .children(trust.refused.as_ref().map(|refused| {
            text(refused.as_str())
                .role("alert")
                .wrap_anywhere()
                .font(SMALL)
                .color(look.color(ColorRole::Error))
        }))
        .child(row().child(small_button(
            s,
            ADD_ID,
            t!("trust.add_dots").into_owned(),
            Face::Plain,
            choose_a_folder,
        )))
}

/// What is trusted, whether the project of the window is by it, and the button that takes it back.
fn line(s: &Window, at: usize, what: &Trusted, look: &Look) -> El {
    let path = home_relative(what.path());
    let kind = match what {
        Trusted::Project(_) => t!("trust.of_project"),
        Trusted::Folder(_) => t!("trust.of_folder"),
    };
    let root = s.project.as_ref();
    let root = root.and_then(|project| project.paths.real_root());
    let kind = match root.is_some_and(|root| what.covers(root)) {
        true => format!("{kind}. {}", t!("trust.of_this_project")),
        false => kind.into_owned(),
    };
    let taken = what.clone();
    let button = small_button(
        s,
        &forget_key(at),
        t!("trust.forget").into_owned(),
        Face::Plain,
        move |s, tx| forget(s, &taken, tx),
    );
    row()
        .role("listitem")
        .label(path.clone())
        .description(kind.clone())
        .w_full()
        .py(8.)
        .gap(16.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .child(
            col()
                .grow(1.)
                .min_w(0.)
                .gap(2.)
                .child(
                    text(path.clone())
                        .font(BODY)
                        .color(look.text())
                        .wrap_anywhere(),
                )
                .child(text(kind).font(SMALL).color(look.muted())),
        )
        .child(button.description(path))
}
