//! What a third-party plugin asks the person says whose question it is (question 13 of docs/decisions/0069, 0084): a list, a
//! prompt and a confirmation. One of a plugin of the program says nothing of the kind.

use webcyclone_core::api::commands::Argument;

use super::kit::*;

const ASKS: &str = "acme.asks";
/// The line of a palette that names the plugin that asks (`webcyclone_ui::palettes`).
const ASKED_BY: &str = "palette-asked-by";

const MANIFEST: &str = r#"id = "acme.asks"
name-key = "name"
version = "1.0.0"
api-version = "0.4.0"
implementation = "ts"
main = "src/main.ts"

[[command]]
id = "acme.asks.list-notes"
title-key = "ask"

[[command]]
id = "acme.asks.ask-name"
title-key = "ask"

[[command]]
id = "acme.asks.ask-to-forget"
title-key = "ask"

[[command]]
id = "acme.asks.forget"
title-key = "ask"

[[command]]
id = "acme.asks.named"
title-key = "ask"
parameters = [{ name = "text", kind = "text", required = true }]

[[pick-list]]
id = "acme.asks.notes"
title-key = "notes"

[[text-prompt]]
id = "acme.asks.name"
title-key = "name-of"
command = "acme.asks.named"

[[confirmation]]
id = "acme.asks.confirm"
title-key = "forget"
text-key = "for-good"
confirm-key = "button"
command = "acme.asks.forget"

[[notification]]
id = "acme.asks.forgotten"
severity = "information"
text-key = "forgotten"
"#;

const STRINGS: &str = "name = \"Notebook\"\nask = \"Ask\"\nnotes = \"Notes\"\nname-of = \"The name of the note\"\n\
                       forget = \"Forget everything?\"\nfor-good = \"It is forgotten for good.\"\nbutton = \"Forget\"\n\
                       forgotten = \"Forgotten\"\n";

const MAIN: &str = r#"import { dialogs, notifications, pickLists, type Plugin } from "webcyclone:plugin";
export default {
  commandHandler: {
    run(command) {
      switch (command) {
        case "acme.asks.list-notes":
          pickLists.show("acme.asks.notes", undefined, { tag: "center" });
          return;
        case "acme.asks.ask-name":
          dialogs.askText("acme.asks.name", "", undefined, []);
          return;
        case "acme.asks.ask-to-forget":
          dialogs.confirm("acme.asks.confirm", [], []);
          return;
        case "acme.asks.forget":
          notifications.show("acme.asks.forgotten", []);
          return;
      }
    },
  },
  pickListHandler: { items: () => [] },
} satisfies Plugin;
"#;

/// PL-9, SEC-1: each question names the plugin; Return in a confirmation does not do what it asks about.
#[test]
fn pl9_what_a_third_party_plugin_asks_says_whose_question_it_is() {
    let profile = Profile::new();
    write(&profile.plugins(), ASKS, MANIFEST, STRINGS, MAIN);
    let running = start(&profile);
    registered(&running, &[ASKS]);
    for question in ["list-notes", "ask-name", "ask-to-forget"] {
        running.execute_by_person(&format!("{ASKS}.{question}"), Vec::<Argument>::new());
        running.until(question, Running::is_palette_open);
        running.settle();
        assert_eq!(
            name_of(&running, ASKED_BY).as_deref(),
            Some("Asked by the plugin Notebook (acme.asks)"),
            "{question}"
        );
        press(&running, "enter");
        press(&running, "escape");
        assert!(!running.is_palette_open(), "{question}");
    }
    running.settle();
    assert!(!has_said(&running, "Forgotten"));
    // A question of the program has no such line.
    running.execute_by_person(webcyclone_ui::plugin::MORE_TOOL_WINDOWS, Vec::new());
    assert!(running.is_palette_open() && !running.shows(ASKED_BY));
}
