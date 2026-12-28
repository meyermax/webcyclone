// Loops that only the limits of the host end: the command spins until the limit of a call, the handler of every
// change of a document until the limit of an event. Meanwhile the editor takes the keys (AR-4).
import { notifications, type Plugin } from "webcyclone:plugin";

let spins = 0;

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.endless.spin") {
        spins += 1;
        console.log(`spin ${spins}`);
        for (;;) {
          // for ever
        }
      }
      notifications.show("acme.endless.answered", [{ name: "spins", value: String(spins) }]);
    },
  },
  documentHandler: {
    event(event) {
      if (event.tag === "changed") {
        for (;;) {
          // for ever
        }
      }
    },
  },
} satisfies Plugin;
