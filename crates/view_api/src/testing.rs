//! For the tests of a view without the application: a host of views with the texts the test gives, which
//! writes down the commands the view runs.
//!
//! ```ignore
//! let host = TestViewHost::new(&[("board.empty", "Nothing typed yet")]);
//! let window = cx.add_empty_window();
//! let view = window.update(|window, cx| factory("", &(host.clone() as Rc<dyn ViewHost>), window, cx));
//! ```

use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use gpui_kit::{App, SharedString, Window};
use webcyclone_plugin_api::texts::Message;

use crate::ViewHost;

/// Texts by their keys, the key itself without one; the commands that were run, in their order.
#[derive(Default)]
pub struct TestViewHost {
    texts: BTreeMap<String, String>,
    ran: RefCell<Vec<String>>,
}

impl TestViewHost {
    pub fn new(texts: &[(&str, &str)]) -> Rc<Self> {
        let texts = texts.iter();
        let texts = texts.map(|(key, text)| ((*key).to_owned(), (*text).to_owned()));
        Rc::new(Self {
            texts: texts.collect(),
            ran: RefCell::default(),
        })
    }

    /// The commands that the view ran, and forgets them.
    pub fn take_ran(&self) -> Vec<String> {
        std::mem::take(&mut self.ran.borrow_mut())
    }
}

impl ViewHost for TestViewHost {
    fn text(&self, key: &str) -> SharedString {
        let text = self.texts.get(key).map_or(key, String::as_str);
        SharedString::new(text)
    }

    /// `%{name}` is the argument `name`, as in the resources of a plugin.
    fn message(&self, message: &Message) -> SharedString {
        let mut text = self.text(&message.key).to_string();
        for argument in &message.arguments {
            text = text.replace(&format!("%{{{}}}", argument.name), &argument.value);
        }
        text.into()
    }

    fn run(&self, command: &str, _: &mut Window, _: &mut App) {
        self.ran.borrow_mut().push(command.to_owned());
    }
}
