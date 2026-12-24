//! The size of the code while one works (E50, ED-151, UI-107, docs/decisions/0180): a point larger or smaller by a key or by the
//! wheel with Cmd, in every place that has the font of the code. It is the window's until it closes: the setting stays, and
//! Reset Font Size and a change of the setting go back to it.

use rune::{El, Tx, WheelEvent};
use webcyclone_core::SettingsStore;

use super::settings::is_on;
use crate::{
    editor::{Editor, sight, splits::layout::Group},
    fonts::CodeFont,
    window::State,
};

pub const INCREASE: &str = "editor.increase-font-size";
pub const DECREASE: &str = "editor.decrease-font-size";
pub const RESET: &str = "editor.reset-font-size";
/// Whether the wheel with Cmd changes the size.
pub const BY_THE_WHEEL: &str = "editor.wheel-changes-font-size";

/// How far a trackpad moves for a point of the size, in points.
const FOR_A_STEP: f32 = 24.;

/// Does a command of the size; `false`: it is not one of them.
pub fn run(s: &mut State, command: &str) -> bool {
    match command {
        INCREASE => resize(s, 1.),
        DECREASE => resize(s, -1.),
        RESET => {
            let settings = s.editor.link.as_ref().map(|link| &link.settings);
            if let Some(size) = settings.map(|settings| CodeFont::read(settings).size) {
                s.code_font.size = size;
            }
        }
        _ => return false,
    }
    true
}

fn resize(s: &mut State, by: f32) {
    s.code_font.size = CodeFont::resized(s.code_font.size, by);
}

/// How many whole steps a turn of the wheel makes; what is left of one waits for the next turn in `rest`.
fn steps(rest: &mut f32, event: &WheelEvent) -> f32 {
    if let Some(ticks) = event.ticks.filter(|ticks| *ticks != 0.) {
        *rest = 0.;
        return ticks.signum();
    }
    if rest.signum() != event.dy.signum() {
        *rest = 0.;
    }
    *rest += event.dy;
    let steps = (*rest / FOR_A_STEP).trunc();
    *rest -= steps * FOR_A_STEP;
    steps
}

/// The viewport of the text hears the wheel when the setting says so; without Cmd the wheel scrolls.
pub(in crate::editor) fn by_the_wheel(viewport: El, settings: Option<&SettingsStore>) -> El {
    if !settings.is_some_and(|settings| is_on(settings, BY_THE_WHEEL)) {
        return viewport;
    }
    viewport.on_wheel(|s: &mut State, event: WheelEvent, _: &mut Tx| {
        // Ctrl on Windows and Linux, as in the reference.
        let is_held = match cfg!(target_os = "macos") {
            true => event.mods.cmd,
            false => event.mods.ctrl,
        };
        if !is_held {
            return false;
        }
        // What the fingers left behind is no turn of a person.
        if !event.momentum {
            let by = steps(&mut s.editor.parts.code_view.wheel, &event);
            resize(s, by);
        }
        true
    })
}

/// The lines have another height than in the last frame: what was at the top of each text is there again.
pub(super) fn follow(editor: &mut Editor, tx: &mut Tx) -> bool {
    let Some(resized) = editor.height.take_resized() else {
        return false;
    };
    let groups = editor.parts.splits.layout().groups();
    let tabs = groups.into_iter().flat_map(Group::tabs);
    for tab in tabs.filter_map(|id| editor.tab(*id)) {
        sight::resize(tab, &resized);
    }
    for id in editor.texts_in_sight() {
        sight::show(editor, id, tx);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// E50, ED-151: a notch is a step, a trackpad moves some points for one; a turn back begins anew.
    #[test]
    fn e50_ed151_the_steps_of_the_wheel() {
        let mut rest = 0.;
        let mut turned = |dy: f32, ticks: Option<f32>| {
            let mut event = WheelEvent::new(0., dy);
            event.ticks = ticks;
            steps(&mut rest, &event)
        };
        assert_eq!(turned(40., Some(1.)), 1.);
        assert_eq!(turned(-120., Some(-3.)), -1.);
        assert_eq!([turned(10., None), turned(10., None)], [0., 0.]);
        assert_eq!(turned(10., None), 1.);
        assert_eq!(turned(-20., None), 0., "the rest of the other way is gone");
        assert_eq!(turned(-30., None), -2.);
    }
}
