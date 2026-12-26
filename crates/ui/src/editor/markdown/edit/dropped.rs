//! A file that is dropped on a Markdown text becomes a link in it, a picture is shown there (L27, ED-147,
//! docs/decisions/0208). A file of the window Project goes where the pointer is; one of the file manager, where the caret
//! is. What is out of the project opens, as on every other text.

use std::path::{Path, PathBuf};

use rune::{DragPayload, El, PointerEvent, TextStyle, Tx};

use super::links::relative;
use crate::{
    editor::{
        Tab,
        files::outside,
        refactor::dragged,
        splits::view::enter_tab,
        take_focus,
        typing::{
            change::{Change, line_end},
            commands::make,
        },
        view::PAD_Y,
    },
    window::State,
};

const PICTURES: [&str; 9] = [
    "png", "jpg", "jpeg", "gif", "svg", "webp", "avif", "bmp", "ico",
];

/// The link to a file for a text in another one.
fn link_to(file: &Path, to: &Path) -> Option<String> {
    let address = relative(file, to)?;
    let name = to.file_name()?.to_str()?;
    let extension = to.extension().and_then(|it| it.to_str());
    let extension = extension.unwrap_or_default().to_ascii_lowercase();
    let is_a_picture = PICTURES.contains(&extension.as_str());
    let sign = if is_a_picture { "!" } else { "" };
    let name = name.replace('[', "\\[").replace(']', "\\]");
    Some(format!("{sign}[{name}]({address})"))
}

/// The place of the text that is the nearest one to a point of its field.
fn place_at(tab: &Tab, [x, y]: [f32; 2], style: TextStyle) -> usize {
    let text = &*tab.snapshot;
    let rows = tab.rows();
    let row = ((y - PAD_Y) / style.line_px()).max(0.) as usize;
    let (line, _) = rows.line_at(row.min(rows.count().saturating_sub(1)));
    let start = tab.start_of(line);
    let end = line_end(text, start);
    let places = text[start..end].char_indices().map(|(at, _)| start + at);
    let places: Vec<usize> = places.chain([end]).collect();
    let is_before = |at: &usize| {
        let [left, top, _, height] = tab.box_of(&(*at..*at), style);
        top + height <= y || top <= y && left <= x
    };
    let next = places.partition_point(is_before);
    places[next.saturating_sub(1)]
}

/// Writes the links into the text of a tab, at a place or at its caret; whether there is one for each file.
fn put(s: &mut State, id: u64, files: &[PathBuf], at: Option<usize>) -> bool {
    let editor = &mut s.editor;
    let (Some(tab), Some(link)) = (editor.tab(id), &editor.link) else {
        return false;
    };
    let root = link.paths.root();
    let links = files.iter().map(|file| {
        let is_here = file.starts_with(root) && file.is_file();
        is_here.then(|| link_to(&tab.file, file))?
    });
    let Some(links) = links.collect::<Option<Vec<String>>>() else {
        return false;
    };
    let links = links.join("\n");
    let place = match at {
        Some(at) => at..at,
        None => {
            let (start, end) = tab.edit.range();
            start..end
        }
    };
    let after = place.start + links.len();
    enter_tab(editor, id);
    make(editor, id, &Change::one(place, links, after));
    take_focus(editor);
    true
}

/// The field of a Markdown text takes files.
pub fn takes(tab: &Tab, field: El) -> El {
    if tab.language != "markdown" {
        return field;
    }
    let id = tab.id;
    field
        .accepts_payload(|s: &State, payload| dragged::files(s, payload).is_some())
        .on_payload_drop(
            move |s: &mut State, payload: &DragPayload, at: PointerEvent, _: &mut Tx| {
                let paths = s.editor.link.as_ref().map(|link| link.paths.clone());
                let (Some(files), Some(paths)) = (dragged::files(s, payload), paths) else {
                    return;
                };
                let files = files.iter().filter_map(|file| paths.absolute(file).ok());
                let files: Vec<PathBuf> = files.collect();
                let style = s.code_font.style();
                let tab = s.editor.tab(id);
                let place = tab.map(|tab| place_at(tab, [at.x, at.y], style));
                put(s, id, &files, place);
            },
        )
        .on_drop_files(move |s: &mut State, files: &[PathBuf], _: &mut Tx| {
            s.editor.parts.tabs.target = None;
            if put(s, id, files, None) {
                return;
            }
            let Some(bar) = s.editor.parts.splits.layout().group_of(id) else {
                return;
            };
            outside::open_dropped(&mut s.editor, files, bar);
            crate::projects::dropped_on_an_editor(s, files);
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// L27, ED-147: a picture is shown, another file is a link.
    #[test]
    fn l27_ed147_the_link_to_a_file() {
        let link = |to: &str| link_to(Path::new("/p/docs/a.md"), Path::new(to)).unwrap();
        assert_eq!(link("/p/a b.PNG"), "![a b.PNG](../a%20b.PNG)");
        assert_eq!(link("/p/docs/x/[id].ts"), "[\\[id\\].ts](x/[id].ts)");
    }
}
