//! What may stand at a place of a file that no language server knows: a file of requests, a Dockerfile. Each of them says
//! its names (`crate::http`, `crate::docker`); here is how a name is offered of which a part is typed.

use crate::api::languages::SymbolKind;

/// A piece of text for the place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// What a person reads in the list: the whole name.
    pub label: String,
    pub detail: Option<String>,
    pub kind: SymbolKind,
    /// What goes in from [`Offers::start`] on, and which part of it the letters that are typed are compared with.
    pub text: String,
    pub name: String,
}

/// The offers of a place. A name such as `Content-Type` is more than a word of an editor: what is typed up to the last
/// letter that no word has stays as it is, and only the rest is offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offers {
    pub start: usize,
    /// Where the name ends that is there already.
    pub end: usize,
    pub offers: Vec<Offer>,
}

/// The letters of a name: more than the ones of a word of an editor.
pub fn is_of_a_name(letter: char) -> bool {
    letter.is_alphanumeric() || matches!(letter, '-' | '_' | '$' | '.')
}

/// The caret, with what stands after it in its line.
#[derive(Clone, Copy, Debug)]
pub struct Place<'a> {
    pub at: usize,
    pub rest: &'a str,
}

impl Place<'_> {
    /// The offers that begin with what is typed up to its last word. `offered`: what a person reads and what goes in.
    /// `is_inside`: the letters after the caret that are a part of the name that is there.
    pub fn of(
        &self,
        typed: &str,
        offered: impl IntoIterator<Item = (String, String)>,
        kind: SymbolKind,
        is_inside: fn(char) -> bool,
    ) -> Option<Offers> {
        let is_of_a_word = |letter: char| letter.is_alphanumeric() || matches!(letter, '_' | '$');
        let cut = typed.rfind(|letter| !is_of_a_word(letter));
        // After the letter itself, which may be longer than a byte.
        let cut = cut.map_or(0, |at| {
            at + typed[at..].chars().next().map_or(0, char::len_utf8)
        });
        let before = &typed[..cut];
        let offers = offered.into_iter().filter_map(|(label, text)| {
            let begins = text.get(..cut)?.eq_ignore_ascii_case(before);
            let text = text[cut..].to_owned();
            (begins && !text.is_empty()).then(|| Offer {
                detail: None,
                kind,
                name: label.get(cut..).unwrap_or_default().to_owned(),
                text,
                label,
            })
        });
        let offers: Vec<Offer> = offers.collect();
        let after = self.rest.find(|letter| !is_inside(letter));
        (!offers.is_empty()).then(|| Offers {
            start: self.at - (typed.len() - cut),
            end: self.at + after.unwrap_or(self.rest.len()),
            offers,
        })
    }
}
