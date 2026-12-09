//! AG-9, AG-11, REL-1 (docs/decisions/0101, 0109): a recording made while a command keeps the instance busy and a change
//! of a setting waits past `Limits::busy` — given up before its code started, then told again once the command ended —
//! has no entry for the call whose code never ran, and has the one told again where its code ran: the replay finds no
//! difference.

use std::time::{Duration, Instant};

use webcyclone_core::{api::values::Value, testing::wait};
use webcyclone_plugin_host::Limits;

use super::shown;
use crate::{World, entries, said, write, write_plugin};

/// Says every change of its setting; its command counts for a while without a pause.
const BUSY_MAIN: &str = r#"import { notifications, settings, toolWindows, type Plugin } from "webcyclone:plugin";
settings.get("acme.rec.word");
export default {
  settingsHandler: {
    changed(key, value) {
      notifications.show("acme.rec.said", [{ name: "what", value: key }, { name: "value", value: String(value.val) }]);
      toolWindows.refresh(`told ${String(value.val)}`, undefined);
    },
  },
  commandHandler: {
    run(): void {
      toolWindows.refresh("busy", undefined);
      let count = 0;
      for (let i = 0; i < 6000000; i++) { count += i % 7; }
      if (count < 0) { throw new Error("never"); }
    },
  },
} satisfies Plugin;
"#;

fn busy_world(limits: Limits) -> World {
    World::with_limits(
        Box::new(|global, _| write_plugin(global, "", BUSY_MAIN)),
        limits,
    )
}

/// AG-9, AG-11, REL-1 (docs/decisions/0109): the change of the setting is given up while the command counts — `busy`
/// is 50 ms here — and told again after it: the recording has one entry `settings-handler.changed`, with the value, at
/// its place after the command; the replay of it passes.
#[test]
fn ag9_ag11_rel1_an_event_told_again_after_a_busy_instance_records_and_replays_without_a_difference()
 {
    let limits = Limits {
        busy: Duration::from_millis(50),
        ..Limits::default()
    };
    let world = busy_world(limits);
    world.ready("acme.rec");
    world.start("acme.rec", Some("busy")).unwrap();
    let command = world
        .test
        .calls
        .run_command("acme.rec.go", Vec::new())
        .expect("the command starts");
    // Its code counts: it said so.
    let deadline = Instant::now() + Duration::from_secs(30);
    while !world
        .test
        .log
        .lock()
        .unwrap()
        .iter()
        .any(|line| line.contains("busy"))
    {
        assert!(Instant::now() < deadline, "the command did not start");
        std::thread::sleep(Duration::from_millis(2));
    }
    world
        .test
        .settings
        .set("acme.rec.word", Value::Text("LAST".into()));
    wait(command).unwrap();
    let deadline = Instant::now() + Duration::from_secs(30);
    while world.plugins.told_again("acme.rec") == 0
        || !world
            .test
            .log
            .lock()
            .unwrap()
            .iter()
            .any(|line| line == "refresh told LAST")
    {
        assert!(
            Instant::now() < deadline,
            "not told again: told again {}, log {:?}",
            world.plugins.told_again("acme.rec"),
            world.test.log.lock().unwrap()
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    world.settle("acme.rec");
    let (kept, _, recording) = world.stop_and_read("acme.rec");
    let entries = entries(&recording);
    let changed: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| *entry == "settings-handler.changed")
        .map(|(at, _)| at)
        .collect();
    let command_at = entries
        .iter()
        .position(|entry| entry == "command-handler.run");
    assert_eq!(
        changed.len(),
        1,
        "one entry: the call given up before its code started has none: {entries:?}"
    );
    assert!(
        command_at < Some(changed[0]),
        "after the command: {entries:?}"
    );
    assert!(
        said(&recording).contains(&("acme.rec.word".to_owned(), "LAST".to_owned())),
        "{:?}",
        said(&recording)
    );
    // Replayed in a world of its own with the same plugin and the same limits.
    let replaying = busy_world(limits);
    replaying.ready("acme.rec");
    write(
        &replaying.folder("acme.rec").join("recordings/busy.json"),
        &std::fs::read_to_string(&kept.file).unwrap(),
    );
    let tested = replaying.test("acme.rec", Some(&["busy"]), 1).unwrap();
    assert!(tested.passed(), "{entries:?}\n{}", shown(&tested));
}
