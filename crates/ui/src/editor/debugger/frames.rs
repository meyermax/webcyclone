//! What stands beside the variables in the window Debug (R9, RN-46, RN-47, docs/decisions/0203): the buttons of the steps, the
//! threads of the programs and the calls of the one that the person looks at. A press on a call brings its line in sight
//! and its variables into the tree.

use rune::{Cursor, El, ScrollSpec, TextStyle, Tx, TxHandler, col, el, row, text};
use rust_i18n::t;
use webcyclone_core::{
    api::{
        icons::{ActionIcon, Icon},
        themes::ColorRole,
    },
    debugger::{Frame, Place, ThreadShown, Why},
};
use webcyclone_view_api::{Look, Says as _, UI_TEXT_SIZE};

use super::{
    console, evaluate,
    plugin::{self, WINDOW},
};
use crate::{
    editor::find::view::{keys_of, picture_button},
    icons::{self, Picture},
    window::State,
};

const WIDTH: f32 = 320.;
const ROW: f32 = 24.;
const BAR: f32 = 30.;
const TEXT: TextStyle = TextStyle::new(UI_TEXT_SIZE, 400.);

/// The key of the panel, and of the list of the calls in it.
pub const PANEL: &str = "debugger-frames";
pub const CALLS: &str = "debugger-calls";
/// The words of a program that runs, or of none.
pub const NOTHING: &str = "debugger-nothing";

pub fn button_key(command: &str) -> String {
    format!("debugger-button-{command}")
}

pub fn thread_key(at: usize) -> String {
    format!("debugger-thread-{at}")
}

pub fn frame_key(at: usize) -> String {
    format!("debugger-frame-{at}")
}

/// The content of the window Debug with the calls beside it; the content of another window as it is.
pub(crate) fn beside(s: &State, window: &str, variables: El) -> El {
    if window != WINDOW {
        return variables;
    }
    let look = &s.look;
    let edge = el().w(1.).h_full().fill(look.border()).a11y_hidden();
    let calls = col()
        .key(PANEL)
        .w(WIDTH)
        .shrink_by(0.)
        .h_full()
        .min_h(0.)
        .child(buttons(s))
        .children(threads(s))
        .child(calls(s));
    let content = col().grow(1.).min_w(0.).h_full().child(tabs(s));
    let content = match s.editor.parts.debugger.console.is_shown {
        true => content.child(console::view(s)).children(evaluate::field(s)),
        false => content
            .children(evaluate::field(s))
            .child(variables.w_full().min_h(0.)),
    };
    row()
        .w_full()
        .items_stretch()
        .child(calls)
        .child(edge)
        .child(content)
}

/// The key of the tab of the variables, and of the console.
pub fn tab_key(is_of_the_console: bool) -> &'static str {
    match is_of_the_console {
        true => "debugger-tab-console",
        false => "debugger-tab-variables",
    }
}

/// What the place at the right of the calls shows: the variables or the console.
fn tabs(s: &State) -> El {
    let look = &s.look;
    let is_shown = s.editor.parts.debugger.console.is_shown;
    let tab = |is_of_the_console: bool| {
        let title = match is_of_the_console {
            true => t!("editor.debugger.console"),
            false => t!("editor.debugger.variables"),
        };
        let is_on = is_of_the_console == is_shown;
        let words = text(title.clone().into_owned()).font(TEXT).color(if is_on {
            look.text()
        } else {
            look.muted()
        });
        let tab = row()
            .key(tab_key(is_of_the_console))
            .role("tab")
            .label(title.into_owned())
            .says_selected(is_on)
            .h(22.)
            .px(8.)
            .center()
            .radius(4.)
            .cursor(Cursor::Pointer)
            .preserve_focus_on_press(true)
            .on_press(move |s: &mut State, _: &mut Tx| {
                s.editor.parts.debugger.console.is_shown = is_of_the_console;
            })
            .child(words);
        match is_on {
            true => tab.fill(look.selected_row()),
            false => tab.hover(look.hover()),
        }
    };
    let clear = is_shown.then(|| console::clear_button(look));
    row()
        .w_full()
        .h(BAR)
        .shrink_by(0.)
        .px(6.)
        .gap(2.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .child(tab(false))
        .child(tab(true))
        .child(el().grow(1.))
        .children(clear)
}

/// The buttons: the ones that do not fit the state of the program are weaker and do nothing.
fn buttons(s: &State) -> El {
    let look = &s.look;
    let own = &s.editor.parts.debugger;
    let (stands, runs) = (own.stands(), own.is_debugged && !own.stands());
    let is_muted = s.project.as_ref().is_some_and(|project| {
        let breakpoints = project.debugger.breakpoints.lock();
        breakpoints.is_muted()
    });
    let all: [(&'static str, Picture, bool); 7] = [
        (plugin::RESUME, icons::resume(), stands),
        (plugin::PAUSE, icons::pause(), runs),
        (
            plugin::STOP,
            icons::picture(&Icon::Action(ActionIcon::Stop)),
            own.is_debugged,
        ),
        (plugin::OVER, icons::step_over(), stands),
        (plugin::INTO, icons::step_into(), stands),
        (plugin::OUT, icons::step_out(), stands),
        (plugin::MUTE, icons::mute_breakpoints(), true),
    ];
    let buttons = all.map(|(command, picture, can)| {
        let title = plugin::title_of(command);
        let keys = keys_of(s, command);
        let pressed = TxHandler::new(move |s: &mut State, tx: &mut Tx| {
            if can {
                let context = crate::palettes::place_keys(s, tx);
                crate::palettes::run_bound(s, command, &context, tx);
            }
        });
        let key = button_key(command);
        let button = picture_button(&key, title, keys.as_ref(), picture, look, pressed);
        let is_down = command == plugin::MUTE && is_muted;
        let button = match is_down {
            true => button.fill(look.selected_row()).says_checked(true),
            false => button,
        };
        match can {
            true => button,
            false => button.opacity(0.4).disabled(true),
        }
    });
    row()
        .w_full()
        .h(BAR)
        .px(6.)
        .gap(2.)
        .center_y()
        .border_sides([0., 0., 1., 0.], look.border())
        .children(buttons)
}

/// The threads that the programs have, when there is more than one: each says whether it stands.
fn threads(s: &State) -> Vec<El> {
    let look = &s.look;
    let own = &s.editor.parts.debugger;
    if own.threads.len() < 2 {
        return Vec::new();
    }
    let rows = own.threads.iter().enumerate().map(|(at, (run, thread))| {
        let standing = own.standing.as_ref();
        let is_looked_at = standing.is_some_and(|it| it.run == *run && it.thread == thread.key);
        let state = match thread.stop {
            Some(_) => t!("editor.debugger.stands"),
            None => t!("editor.debugger.runs"),
        };
        let key = thread.key.clone();
        let run = *run;
        line(
            &thread_key(at),
            &name_of(thread),
            &state,
            is_looked_at,
            look,
        )
        .on_press(move |s: &mut State, _: &mut Tx| super::look_at_a_thread(s, run, &key))
    });
    let list = col()
        .w_full()
        .py(2.)
        .border_sides([0., 0., 1., 0.], look.border())
        .children(rows.collect::<Vec<_>>());
    vec![list]
}

/// `main.js (4711)`.
fn name_of(thread: &ThreadShown) -> String {
    // Of a program that ran already nobody has said the number.
    match thread.key.thread.is_empty() && thread.pid != 0 {
        true => format!("{} ({})", thread.name, thread.pid),
        false => thread.name.clone(),
    }
}

/// The calls of the thread that the person looks at. The ones of libraries in a row are one line, unless the person wants
/// to see them.
fn calls(s: &State) -> El {
    let look = &s.look;
    let own = &s.editor.parts.debugger;
    let list = col()
        .key(CALLS)
        .role("list")
        .label(t!("editor.debugger.calls").into_owned())
        .w_full()
        .grow(1.)
        .min_h(0.)
        .py(2.)
        .scroll(ScrollSpec::default());
    let Some(standing) = own.standing.as_ref().filter(|_| own.stands()) else {
        let runs = s
            .project
            .as_ref()
            .map(|project| project.debugger.runs.all());
        let mut runs = runs.unwrap_or_default().into_iter();
        let waits = runs.find_map(|run| run.session.waits_at());
        let words = match (own.is_debugged, waits) {
            (true, Some(port)) => t!("editor.debugger.waits_at", port = port),
            (true, None) => t!("editor.debugger.program_runs"),
            (false, _) => t!("editor.debugger.nothing_runs"),
        };
        let words = text(words.into_owned())
            .key(NOTHING)
            .role("status")
            .font(TEXT)
            .color(look.muted())
            .w_full()
            .wrap();
        return list.child(el().w_full().padding(10.).child(words));
    };
    let mut rows = vec![why(&standing.stop.why, look)];
    let mut hidden = 0;
    let frames = &standing.stop.frames;
    for (at, frame) in frames.iter().enumerate() {
        let is_shown = own.shows_libraries || !frame.is_library || at == standing.frame;
        if !is_shown {
            hidden += 1;
            let is_last = frames
                .get(at + 1)
                .is_none_or(|next| !next.is_library || at + 1 == standing.frame);
            if is_last {
                rows.push(libraries(hidden, at, look));
                hidden = 0;
            }
            continue;
        }
        if frame.id.is_none() && at > 0 && frames[at - 1].id.is_some() {
            let words = text(t!("editor.debugger.awaited").into_owned())
                .font(TEXT)
                .color(look.muted());
            rows.push(row().h(ROW).px(10.).center_y().child(words));
        }
        let (name, place) = words_of(frame);
        let row = line(&frame_key(at), &name, &place, at == standing.frame, look);
        let row = match frame.is_library || frame.id.is_none() {
            true => row.opacity(0.65),
            false => row,
        };
        rows.push(row.on_press(move |s: &mut State, _: &mut Tx| super::look_at(s, at)));
    }
    list.children(rows)
}

/// Why the program stands, over the calls.
fn why(why: &Why, look: &Look) -> El {
    let (words, color) = match why {
        Why::Breakpoints(_) => (
            t!("editor.debugger.at_a_breakpoint").into_owned(),
            look.muted(),
        ),
        Why::Asked => (t!("editor.debugger.stands").into_owned(), look.muted()),
        Why::Statement => (
            t!("editor.debugger.at_a_statement").into_owned(),
            look.muted(),
        ),
        Why::Error(error) => {
            let error = webcyclone_core::debugger::values::first_lines(error);
            (error.to_owned(), look.color(ColorRole::Error))
        }
        Why::Other(other) => (other.clone(), look.muted()),
    };
    let words = text(words).font(TEXT).color(color).wrap().selectable(true);
    el().w_full().px(10.).py(4.).child(words)
}

/// `3 frames of libraries`: a press shows them.
fn libraries(count: usize, at: usize, look: &Look) -> El {
    let words = t!("editor.debugger.hidden_calls", count = count).into_owned();
    line(&format!("debugger-hidden-{at}"), &words, "", false, look)
        .opacity(0.65)
        .on_press(|s: &mut State, _: &mut Tx| {
            s.editor.parts.debugger.shows_libraries = true;
        })
}

/// The name of a call and where it is: `total`, `cart.ts:12`.
pub fn words_of(frame: &Frame) -> (String, String) {
    let name = match frame.function.as_str() {
        "" => t!("editor.debugger.anonymous").into_owned(),
        name => name.to_owned(),
    };
    let place = match &frame.place {
        Place::File(path, at) => {
            let file = path.file_name().unwrap_or(path.as_os_str());
            format!("{}:{}", file.to_string_lossy(), at.line + 1)
        }
        Place::Script(script, at) => format!("{script}:{}", at.line + 1),
    };
    (name, place)
}

/// A row: a name, and what is said of it after it.
fn line(key: &str, name: &str, detail: &str, is_selected: bool, look: &Look) -> El {
    let whole = match detail {
        "" => name.to_owned(),
        detail => format!("{name}, {detail}"),
    };
    let row = row()
        .key(key.to_owned())
        .role("listitem")
        .label(whole)
        .says_selected(is_selected)
        .w_full()
        .h(ROW)
        .px(10.)
        .gap(8.)
        .center_y()
        .cursor(Cursor::Pointer)
        .hover(look.hover())
        .preserve_focus_on_press(true)
        .child(
            text(name.to_owned())
                .font(TEXT)
                .color(look.text())
                .truncate(),
        )
        .child(
            text(detail.to_owned())
                .font(TEXT)
                .color(look.muted())
                .truncate(),
        );
    match is_selected {
        true => row.fill(look.selected_row()),
        false => row,
    }
}
