//! Files dropped on a place of a native view (UI-152, U11, U33, docs/decisions/0189): the view says which of its places take
//! them (`ViewHost::takes_files`) and gets their paths (`NativeView::take_files`). They come from the file manager, from the
//! rows of the window Project and from the tabs of the editors; a view that is a tab of the editors itself leaves the tabs
//! to its split, which they move into.

use std::{
    cell::RefCell,
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    rc::Rc,
};

use rune::{DragPayload, El, PayloadHover, PointerEvent, Tx, el};
use webcyclone_view_api::{Dropped, Look};

use super::native;
use crate::{editor::refactor::dragged, window::State};

/// The mark of the place that takes what is dragged.
pub const TARGET_KEY: &str = "native-drop-target";
const TINT: f32 = 0.16;

/// A place of a native view.
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Place {
    /// The contribution of the view, and what its tab was opened with.
    pub(super) view: String,
    pub(super) key: String,
    /// As the view calls it.
    pub(super) name: String,
}

/// The place that the pointer is over with files for it.
pub(super) type Aim = Rc<RefCell<Option<Place>>>;

pub(super) fn takes_files(aim: &Aim, place: Place, view: El, look: &Look) -> El {
    let is_aimed_at = aim.borrow().as_ref() == Some(&place);
    let (over, dragged_over) = ((aim.clone(), place.clone()), (aim.clone(), place.clone()));
    let (outside, accepts) = (place.clone(), place.clone());
    let view = view
        .on_drop_files(move |s: &mut State, files: &[PathBuf], tx: &mut Tx| {
            give(s, &outside, files, tx);
        })
        .on_drop_hover(move |s: &mut State, is_over, _tx: &mut Tx| {
            point(s, &over.0, &over.1, is_over);
        })
        .accepts_payload(move |s: &State, payload| !files(s, &accepts, payload).is_empty())
        .on_payload_hover(move |s: &mut State, hover: &PayloadHover, _tx: &mut Tx| {
            point(s, &dragged_over.0, &dragged_over.1, hover.over());
        })
        .on_payload_drop(
            move |s: &mut State, payload: &DragPayload, _at: PointerEvent, tx: &mut Tx| {
                let files = files(s, &place, payload);
                give(s, &place, &files, tx);
            },
        );
    if !is_aimed_at {
        return view;
    }
    view.child(
        el().key(TARGET_KEY)
            .pin(Some(0.), Some(0.), Some(0.), Some(0.))
            .fill(look.accent().alpha(TINT))
            .a11y_hidden(),
    )
}

fn files(s: &State, place: &Place, payload: &DragPayload) -> Vec<PathBuf> {
    let is_in_a_tool_window = s.tool_windows.panel(&place.view).is_some();
    dragged::paths(s, payload, is_in_a_tool_window)
}

/// The pointer came to a place with files, or left it.
fn point(s: &mut State, aim: &Aim, place: &Place, is_over: bool) {
    let mut aim = aim.borrow_mut();
    let was_here = aim.as_ref() == Some(place);
    if is_over == was_here {
        return;
    }
    // The place that the pointer came to may have said so already.
    *aim = is_over.then(|| place.clone());
    s.tool_windows.draw_the_rows_anew();
}

fn give(s: &mut State, place: &Place, files: &[PathBuf], tx: &mut Tx) {
    let Some(view) = native::view_of(s, &place.view, &place.key) else {
        return;
    };
    let files = files.iter().map(|path| Dropped {
        is_directory: path.is_dir(),
        path: path.clone(),
    });
    let files: Vec<Dropped> = files.collect();
    // A view that panics takes nothing (REL-1).
    let given = catch_unwind(AssertUnwindSafe(|| {
        view.take_files(&place.name, &files);
        view.focus_key()
    }));
    if let Ok(Some(key)) = given {
        tx.focus_when_shown(key, false);
    }
}
