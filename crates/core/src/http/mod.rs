//! The HTTP client (R27, RN-96, RN-97, RN-98, docs/decisions/0205): the requests of a file `.http`, the variables they
//! are filled with, and the server that answers them. The form of the file is the one of the open specification "HTTP
//! Request in Editor". Nothing here draws or keeps a state of the window.

mod browser;
mod complete;
mod curl_words;
mod parse;
mod postman;
mod pretty;
mod script;
mod send;
mod sign_in;
mod variables;

pub use browser::{Door, NoCode, Page};
pub use complete::offers;
pub use curl_words::{from_curl, is_curl, to_curl};
pub use parse::{Body, Field, HttpFile, Piece, Request, Tags, parse};
pub use postman::{Imported, from_postman};
pub use pretty::pretty_json;
pub use script::{Left, Source, Test, Told, left, module, reason, scripts};
pub use send::{Answer, LONGEST_ANSWER, Outgoing, Refusal, Way, curl, outgoing, send};
pub use sign_in::{Asks, Secure, SignInRefused, sign_ins, token_name, token_of};
pub use variables::{Chance, Environments, FILES, Fill, Filled, places};
