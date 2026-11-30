//! The core side of the lists of choices and of the prompts for a line of text (GIT-4, docs/decisions/0051,
//! 0057): what a plugin asks with `pick-lists.show` and `dialogs.ask-text` (`webcyclone_core::PickListService`)
//! the window of its project shows. The core draws, the plugin gives the data (AR-5).
//!
//! - A list ([`PickListView`]) opens at once and says that it loads while the core asks the plugin for its
//!   items (`pick-list-handler.items`, within the limit of a command); what the user types meanwhile stays in
//!   its field and filters the items when they come (AR-4). It is shown above the status item of the plugin
//!   that the plugin named, or in the middle of the window at the top, as Search Everywhere, while the item is
//!   not shown. Enter runs the command of the item, Escape closes it.
//! - A prompt ([`TextPromptView`]) shows its field with the text the plugin gave, selected, and under it why
//!   the answer before was not taken; Enter runs the command of the prompt with what was typed, Escape
//!   nothing. A prompt that asks again after an error has what the user typed: the plugin gives it back.
//! - One thing over the window at a time: whatever was shown before closes. A list or a prompt whose
//!   contribution is removed closes. Each window of a project has its own services (UI-8).

mod list;
mod prompt;

use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Entity, Window};
use webcyclone_core::{Calls, PickRequest, PickRequests, Registry, api::commands::Commands};

pub(crate) use list::{ANCHORED_WIDTH, CENTER_WIDTH};
pub use list::{PICK_LIST_ID, PICK_LIST_NOTE_ID, PICK_LIST_TITLE_ID, PickListView};
pub(crate) use prompt::WIDTH as PROMPT_WIDTH;
pub use prompt::{TEXT_PROMPT_ERROR_ID, TEXT_PROMPT_ID, TEXT_PROMPT_INPUT_ID, TextPromptView};

use crate::MainWindow;

/// What the lists and the prompts of a window work with.
#[derive(Clone)]
pub struct PickServices {
    pub registry: Registry,
    pub calls: Calls,
    /// Runs the command of a choice or of an answer, and tells the user what went wrong with it.
    pub commands: Arc<dyn Commands>,
}

/// Shows what the plugins of the project ask for in its window, as long as the window is there. Call it once,
/// after the window of the project opened.
pub fn connect(
    main_window: &Entity<MainWindow>,
    requests: PickRequests,
    services: PickServices,
    window: &Window,
    cx: &App,
) {
    let main_window = main_window.downgrade();
    window
        .spawn(cx, async move |cx| {
            while let Some(pending) = requests.next().await {
                // Whatever was shown before closes: of what came at once, the last one is shown.
                let Some(last) = pending.into_iter().last() else {
                    continue;
                };
                let shown = cx.update(|window, cx| {
                    let Some(main_window) = main_window.upgrade() else {
                        return false;
                    };
                    show(&main_window, last, &services, window, cx);
                    true
                });
                if !matches!(shown, Ok(true)) {
                    return; // the window is closed
                }
            }
        })
        .detach();
}

fn show(
    main_window: &Entity<MainWindow>,
    request: PickRequest,
    services: &PickServices,
    window: &mut Window,
    cx: &mut App,
) {
    let weak = main_window.downgrade();
    match request {
        PickRequest::Show {
            plugin,
            list,
            context,
            anchor,
        } => {
            let services = services.clone();
            let view =
                cx.new(|cx| PickListView::new(weak, services, plugin, list, context, window, cx));
            main_window.update(cx, |main_window, cx| {
                main_window.show_pick_list(view, anchor, window, cx);
            });
        }
        PickRequest::Ask {
            plugin,
            prompt,
            initial,
            error,
            arguments,
        } => {
            let services = services.clone();
            let asked = prompt::Asked {
                plugin,
                prompt,
                initial,
                error,
                arguments,
            };
            let view = cx.new(|cx| TextPromptView::new(weak, services, asked, window, cx));
            main_window.update(cx, |main_window, cx| {
                main_window.show_text_prompt(view.clone(), window, cx);
            });
            view.update(cx, |view, cx| view.select_all(window, cx));
        }
    }
}
