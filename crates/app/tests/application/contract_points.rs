//! AG-2, AG-6, AG-7: the extension points of the contract through the running application (docs/decisions/0099):
//! `contract.list` and `contract.get` give the same by the socket, `webcyclone ctl` and the bridge of MCP, the answer
//! is the page of the point as data, and an unknown name says which names are near it.

use gpui_kit::TestAppContext;
use serde_json::json;
use webcyclone_control_api::points;

use crate::{control_calls::api, support::Profile};

#[gpui_kit::test]
fn ag2_ag6_ag7_the_extension_points_by_each_face(cx: &mut TestAppContext) {
    let profile = Profile::new();
    let running = profile.start(cx);
    let api = api(&profile, &running);

    let listed = api.faces("contract.list", json!({})).expect("the points");
    assert_eq!(listed["version"], webcyclone_core::api::VERSION);
    let names: Vec<&str> = listed["points"]
        .as_array()
        .expect("points")
        .iter()
        .map(|point| point["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, points::names().collect::<Vec<_>>());
    assert!(!names.contains(&"plugins"), "only built-in plugins use it");

    let point = api
        .faces("contract.get", json!({"name": "command-handler"}))
        .expect("a point");
    assert_eq!(point["kind"], "handler");
    assert_eq!(point["script"], "commandHandler");
    assert_eq!(point["example"]["id"], "author.counter");
    let files = point["example"]["files"].as_array().expect("its files");
    assert!(files.iter().any(|file| file["path"] == "src/main.ts"));
    assert_eq!(
        point,
        serde_json::to_value(points::get("command-handler").unwrap()).unwrap(),
        "the answer is what the binary carries"
    );

    let refused = |name: &str| match api.faces("contract.get", json!({"name": name})) {
        Ok(answer) => panic!("{name} is no point of the reference and was answered: {answer}"),
        Err(error) => error,
    };
    let unknown = refused("commandHandler");
    assert_eq!(unknown.code, "contract.unknown-point");
    assert!(unknown.fix.contains("command-handler"), "{}", unknown.fix);
    let closed = refused("vcs");
    assert_eq!(closed.code, "contract.unknown-point");
    assert!(
        closed.message.contains("only built-in plugins"),
        "{}",
        closed.message
    );
}
