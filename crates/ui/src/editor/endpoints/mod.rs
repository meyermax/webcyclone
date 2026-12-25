//! The tool window Endpoints (R29, RN-106, NV-192, LG-043, docs/decisions/0205): the routes of the servers of the project,
//! with the way to their code and a request to each. What a route is says `webcyclone_core::routes`; [`index`] knows the
//! ones of the files and what changed since, [`plugin`] looks at the files and is the tool window.

pub mod index;
pub mod plugin;

use rune::Tx;
use webcyclone_core::api::{commands::Argument, errors::ApiError};

use super::{bookmarks::plugin::text_of, http};
use crate::window::State;

/// The command of the plugin that the window does: a new file with the request, which the argument has.
pub fn run(
    s: &mut State,
    command: &str,
    args: &[Argument],
    _tx: &mut Tx,
) -> Option<Result<(), ApiError>> {
    if command != plugin::OPEN_REQUEST {
        return None;
    }
    if let Some(text) = text_of(args, plugin::TEXT) {
        http::window::open_a_file_with(s, text.to_owned());
    }
    Some(Ok(()))
}
