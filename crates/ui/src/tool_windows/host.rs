//! What the window does for the native views of plugins (`webcyclone_view_api::ViewHost`; station S2,
//! docs/decisions/0163): the pictures, the colors of the code, the keys of a command, and running a command as the
//! person does. One for the window: every view gets it once it is made ([`super::native::make`]).

use std::{cell::RefCell, rc::Rc};

use rune::{Color, El};
use webcyclone_core::{KeymapStore, api::icons::Icon};
use webcyclone_view_api::{CodeColors, Glyph, ViewHost};

use super::shown_keys;
use crate::{bell::Bell, editor::code, icons, project::Project};

/// The host of the views of a window.
pub(crate) struct Host {
    keymap: KeymapStore,
    /// The commands the views asked for since the last frame.
    wanted: RefCell<Vec<String>>,
    bell: Bell,
}

impl Host {
    pub(crate) fn of(project: &Project, bell: &Bell) -> Rc<Self> {
        Rc::new(Self {
            keymap: project.keymap.clone(),
            wanted: RefCell::default(),
            bell: bell.clone(),
        })
    }

    /// The commands the views asked for, once: the window runs them where the focus is.
    pub(crate) fn take_commands(&self) -> Vec<String> {
        self.wanted.take()
    }
}

impl ViewHost for Host {
    fn icon(&self, icon: &Icon, size: f32, dark: bool, tint: Option<Color>) -> El {
        icons::picture(icon).element(dark, size, tint)
    }

    fn glyph(&self, glyph: Glyph, size: f32, dark: bool, tint: Option<Color>) -> El {
        icons::glyph(glyph).element(dark, size, tint)
    }

    fn run(&self, command: &str) {
        self.wanted.borrow_mut().push(command.to_owned());
        // The next frame polls the window, which takes the command.
        self.bell.ring();
    }

    fn shortcut(&self, command: &str) -> Option<String> {
        let keymap = self.keymap.keymap();
        keymap.shortcuts(command).first().map(shown_keys)
    }

    fn code_colors(&self) -> CodeColors {
        code::code_colors()
    }
}
