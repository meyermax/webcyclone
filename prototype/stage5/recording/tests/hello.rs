mod common;

use common::*;
use webcyclone_stage5_recording_probe::{
    player::Matching,
    session::{Session, Start, replay},
};

#[test]
fn ag9_ag11_hello_is_recorded_and_replays() {
    let plugin = draft(&example("acme.hello"));
    let session = Session::start(engine(), &plugin, Start::default());
    for _ in 0..3 {
        session.command("acme.hello.greet", Vec::new()).unwrap();
    }
    let recording = session.finish("greet");
    println!("{}", pretty(&recording));
    let report = replay(engine(), &recording, "recordings/greet.json", &plugin, Matching::Strict);
    assert!(report.divergences.is_empty(), "{}", report.text());
}
