//! RU-8, REL-1 (stage R, station R1, docs/decisions/0047, 0156): the refusal of the system to write is a state of the
//! process, so its test has a process of its own: in a binary of several tests a window of another test would show the
//! card, and a write of another test would take the refusal away.

#[path = "../support/mod.rs"]
mod support;

use webcyclone_core::writes;
use webcyclone_ui::{
    State,
    shell::cards,
    testing::{element_text, headless, settle, wait_until},
};

/// RU-8, REL-1: when the system refuses this process to write — "not permitted" where the permissions let the person
/// write — the window says it in one card of its own, and the card goes when a write works again.
#[test]
fn ru8_rel1_the_refusal_of_the_system_to_write_is_one_card_until_a_write_works() {
    let project = support::project();
    let mut rt = headless(State::opening(project.startup(), None), false);
    wait_until(&mut rt, "the project is open", |s| s.project.is_some());
    // The list of recent projects is written when the project opens: a write that works takes the refusal away.
    wait_until(&mut rt, "the recent projects are written", |s| {
        !s.shell.title.recent.is_empty()
    });
    settle(&mut rt, 2);
    assert!(rt.find(cards::WRITE_REFUSAL_KEY).is_none());
    let file = project.root().join("refused.txt");
    let not_permitted = std::io::Error::from_raw_os_error(1);
    let _ = writes::failed_to_write(writes::Place::Data, &file, not_permitted);
    wait_until(&mut rt, "the card of the refusal", |s| {
        s.shell.cards.refused
    });
    settle(&mut rt, 30);
    let card = element_text(&rt, cards::WRITE_REFUSAL_KEY).expect("the card");
    assert!(card.contains("WebCyclone cannot write files"), "{card}");
    let partial = project.root().join("refused.txt.partial");
    webcyclone_core::write_whole(&file, &partial, b"written").unwrap();
    wait_until(&mut rt, "a write works again", |s| !s.shell.cards.refused);
    settle(&mut rt, 60);
    assert!(rt.find(cards::WRITE_REFUSAL_KEY).is_none());
}
