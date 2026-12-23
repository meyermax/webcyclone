//! `window.elements`, `window.picture`: the window of a project as the person sees it (RS-4, docs/decisions/0165). The
//! window reads its own last frame (`webcyclone_ui::seen`) and takes out what an agent does not read; here is the shape
//! of the answers and the file of a picture, written off the main thread (AR-4).

use std::{
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use webcyclone_control_api::{
    Call, Handlers, Pending,
    commands::acting,
    window::{
        Element, ElementState, WindowElements, WindowElementsAnswer, WindowElementsInput,
        WindowPicture, WindowPictureAnswer, WindowPictureInput, refusals,
    },
};
use webcyclone_core::{
    api::errors::ApiError,
    writes::{self, Kind, Patience, Place},
};
use webcyclone_ui::{
    State,
    seen::{self, NoPicture, Picture, Png, Rect},
};

use super::project;

/// The folder of the pictures in the data directory, and how many are kept there.
const PICTURES: &str = "pictures";
const KEPT: usize = 20;

pub(super) fn register(handlers: &mut Handlers<State>) {
    handlers.long::<WindowElements>(elements);
    handlers.long::<WindowPicture>(picture);
}

fn elements(
    cx: &mut State,
    call: Call,
    input: WindowElementsInput,
) -> Pending<WindowElementsAnswer> {
    if let Err(error) = project::is_open(cx, &call) {
        return Pending::ready(Err(error));
    }
    let (answer, seen) = async_channel::bounded(1);
    let asked = cx.main_thread().post(Box::new(move |_, tx| {
        seen::look(tx, move |seen| {
            let _ = answer.try_send(seen);
        });
    }));
    Pending::new(async move {
        let gone = |_| acting::gone("method window.elements");
        asked.map_err(gone)?;
        let seen = seen
            .recv()
            .await
            .map_err(|_| gone(webcyclone_ui::jobs::Gone))?;
        let found = match &input.under {
            None => seen.elements.as_slice(),
            Some(id) => seen.under(id).ok_or_else(|| {
                let known = seen.elements.iter().filter_map(|e| e.id.as_deref());
                refusals::unknown(id, known)
            })?,
        };
        let above = found.first().map_or(0, |element| element.depth);
        let total = found.len() as u32;
        let elements: Vec<Element> = found
            .iter()
            .skip(input.first() as usize)
            .take(input.count() as usize)
            .map(|element| shown(element, above))
            .collect();
        Ok(WindowElementsAnswer {
            size: seen.size.map(|side| side.round() as i32),
            visible: seen.visible,
            truncated: total
                .saturating_sub(input.first())
                .saturating_sub(elements.len() as u32),
            total,
            elements,
        })
    })
}

fn shown(element: &seen::Element, above: u32) -> Element {
    let states = [
        (element.focused, ElementState::Focused),
        (element.selected, ElementState::Selected),
        (element.disabled, ElementState::Disabled),
        (element.busy, ElementState::Busy),
        (element.expanded == Some(true), ElementState::Expanded),
        (element.expanded == Some(false), ElementState::Collapsed),
        (element.checked == Some(true), ElementState::Checked),
        (element.checked == Some(false), ElementState::Unchecked),
        (element.withheld, ElementState::Withheld),
    ];
    Element {
        depth: element.depth - above,
        role: element.role.to_owned(),
        id: element.id.clone(),
        name: element.name.clone(),
        text: element.text.clone(),
        description: element.description.clone(),
        rect: points(&element.rect),
        states: states
            .into_iter()
            .filter_map(|(is, state)| is.then_some(state))
            .collect(),
    }
}

fn points(rect: &Rect) -> [i32; 4] {
    rect.map(|side| side.round() as i32)
}

fn picture(cx: &mut State, call: Call, input: WindowPictureInput) -> Pending<WindowPictureAnswer> {
    if let Err(error) = project::is_open(cx, &call) {
        return Pending::ready(Err(error));
    }
    let Some(folder) = super::channel::data_dir(cx).map(|data| data.join(PICTURES)) else {
        return Pending::ready(Err(refusals::no_picture("there is no data directory")));
    };
    let (answer, taken) = async_channel::bounded(1);
    let under = input.under.clone();
    let asked = cx.main_thread().post(Box::new(move |_, tx| {
        seen::picture(under, tx, move |picture| {
            let _ = answer.try_send(picture);
        });
    }));
    // The pixels are gone over and the file is written by a task of the program, not on the thread of the server.
    let written = crate::program::off_main(cx, async move {
        let gone = |_| acting::gone("method window.picture");
        asked.map_err(gone)?;
        let taken = taken
            .recv()
            .await
            .map_err(|_| gone(webcyclone_ui::jobs::Gone))?;
        match taken {
            Ok(picture) => kept(picture, &folder).await,
            Err(NoPicture::NotSeen) => Err(refusals::not_seen()),
            Err(NoPicture::NoElement(known)) => Err(refusals::unknown(
                input.under.as_deref().unwrap_or_default(),
                known.iter().map(String::as_str),
            )),
            Err(NoPicture::Failed(why)) => Err(refusals::no_picture(&why)),
        }
    });
    Pending::new(written)
}

/// Writes the picture and removes the old ones.
async fn kept(picture: Picture, folder: &Path) -> Result<WindowPictureAnswer, ApiError> {
    let Some(png) = picture.png() else {
        return Err(refusals::no_picture("the frame has no pixels there"));
    };
    let file = folder.join(name());
    let Png {
        bytes,
        width,
        height,
        scale,
        origin,
        withheld,
    } = png;
    let (into, path) = (folder.to_owned(), file.clone());
    let written = writes::write(
        folder,
        Place::Data,
        Kind::Whole,
        Patience::Again,
        None,
        move || {
            write(&into, &path, &bytes)
                .map_err(|error| writes::failed_to_write(Place::Data, &into, error))
        },
    );
    written
        .await
        .map_err(|error| refusals::no_picture(&error.to_string()))?;
    remove_old(folder);
    Ok(WindowPictureAnswer {
        file: file.display().to_string(),
        width,
        height,
        scale,
        origin: origin.map(|side| side.round() as i32),
        withheld: withheld.iter().map(points).collect(),
    })
}

/// The names sort by the time they were taken at.
fn name() -> String {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let now = now.map_or(0, |now| u64::try_from(now.as_millis()).unwrap_or(0));
    // Two pictures of one millisecond have names of their own.
    let next = |last: u64| Some(now.max(last + 1));
    let last = LAST
        .try_update(Ordering::Relaxed, Ordering::Relaxed, next)
        .unwrap_or_default();
    format!("window-{}.png", now.max(last + 1))
}

/// Only the user reads the file, as everything in the data directory.
fn write(folder: &Path, file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    writes::create_dir_all(folder, Some(0o700))?;
    // Nobody has the name: `name` gives each one once.
    writes::open(options.write(true).create_new(true), file)?.write_all(bytes)
}

/// Keeps the last [`KEPT`] pictures. One that is not removed now is removed after the next picture.
fn remove_old(folder: &Path) {
    let Ok(files) = std::fs::read_dir(folder) else {
        return;
    };
    let mut pictures: Vec<PathBuf> = files
        .filter_map(|file| Some(file.ok()?.path()))
        .filter(|path| {
            let name = path.file_name().and_then(|name| name.to_str());
            name.is_some_and(|name| name.starts_with("window-") && name.ends_with(".png"))
        })
        .collect();
    pictures.sort();
    let old = pictures.len().saturating_sub(KEPT);
    for path in &pictures[..old] {
        let _ = std::fs::remove_file(path);
    }
}
