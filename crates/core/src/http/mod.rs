//! The HTTP client (R27, RN-96, RN-97, RN-98, docs/decisions/0205): the requests of a file `.http`, the variables they
//! are filled with, and the server that answers them. The form of the file is the one of the open specification "HTTP
//! Request in Editor". Nothing here draws or keeps a state of the window.

mod complete;
mod parse;
mod pretty;
mod send;
mod variables;

pub use complete::{Offer, Offers, offers};
pub use parse::{Body, Field, HttpFile, Piece, Request, Tags, parse};
pub use pretty::pretty_json;
pub use send::{Answer, LONGEST_ANSWER, Outgoing, Refusal, curl, outgoing, send};
pub use variables::{Chance, Environments, FILES, Fill, Filled, places};
