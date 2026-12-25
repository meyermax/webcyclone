//! The marks before the numbers of the lines that run something: a request of a file `.http` (R27), the
//! image of a Dockerfile (R31), a service of Compose (R30). A part finds them when
//! it reads a new version of the text, with their lines, so a frame draws the ones in sight and counts nothing.

use rune::{Cursor, El, Tx, el};
use webcyclone_core::api::icons::{ActionIcon, Icon};
use webcyclone_view_api::Look;

use super::{
    Tab,
    code_view::{marks::LANE, rows::Rows},
    docker, http,
    splits::view::enter_tab,
    view::PAD_Y,
    words,
};
use crate::{icons, window::State};

/// The size of the picture of a mark.
const PICTURE: f32 = 12.;

/// What a press of a mark does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
    /// Sends the request whose line starts at the byte.
    Send(usize),
    /// Builds the image, or the stage, whose `FROM` starts at the byte.
    Build(usize),
    /// Starts the service, or all of them, whose name starts at the byte; a menu when it runs.
    Service(usize),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub key: String,
    pub line: usize,
    /// What it does, for the person.
    pub title: String,
    pub press: Press,
}

/// The lines of these places of a text, which are in its order: the text is read once.
pub fn lines_of(text: &str, places: impl IntoIterator<Item = usize>) -> Vec<usize> {
    let (mut line, mut at) = (0, 0);
    let lines = places.into_iter().map(|place| {
        line += text[at..place.max(at)].matches('\n').count();
        at = place.max(at);
        line
    });
    lines.collect()
}

/// The marks of a text as it is now; one that changed since they were found has none for a frame.
fn of(tab: &Tab) -> &[Mark] {
    docker::run_marks(tab).unwrap_or_else(|| http::run_marks(tab))
}

/// Whether the text has a place for them.
pub fn has_a_lane(tab: &Tab) -> bool {
    http::file_of(tab).is_some() || docker::run_marks(tab).is_some()
}

pub fn view(
    s: &State,
    tab: &Tab,
    rows: &Rows,
    look: &Look,
    left: f32,
    line_height: f32,
    height: f32,
) -> Vec<El> {
    let in_sight = words::rows_in_sight(tab, rows, line_height, height);
    let id = tab.id;
    let is_dark = look.dark;
    let marks = of(tab).iter().filter_map(|mark| {
        let row = rows.of(rows.shown(mark.line));
        let press = mark.press;
        in_sight.contains(&row).then(|| {
            let now = docker::running(s, tab, mark);
            let (icon, title) = now.unwrap_or_else(|| (ActionIcon::Run, mark.title.clone()));
            let picture = icons::picture(&Icon::Action(icon));
            el().key(mark.key.clone())
                .role("button")
                .label(title.clone())
                .help(title)
                .pin(
                    Some(left),
                    Some(PAD_Y + row as f32 * line_height),
                    None,
                    None,
                )
                .w(LANE)
                .h(line_height)
                .center()
                .cursor(Cursor::Pointer)
                .child(picture.element(is_dark, PICTURE, None).a11y_hidden())
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    enter_tab(&mut s.editor, id);
                    match press {
                        Press::Send(start) => http::client::send(s, Some(start)),
                        Press::Build(start) => docker::build(s, start),
                        Press::Service(start) => docker::press_service(s, start, tx),
                    }
                })
        })
    });
    marks.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// R27: the lines of the marks, of which two may be in one line.
    #[test]
    fn r27_the_lines_of_the_marks() {
        let text = "a\nб\n\nc d";
        assert_eq!(lines_of(text, [0, 2, 6, 8]), [0, 1, 3, 3]);
        assert!(lines_of("", []).is_empty());
    }
}
