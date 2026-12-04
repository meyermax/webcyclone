// Code that takes more than it may: time, memory, stack, the size of an answer (PL-16).
import { toolWindows } from "webcyclone:plugin";

let count = 0;

function deep(depth) {
  return deep(depth + 1) + 1;
}

async function loopForever() {
  for (;;) {}
}

export default {
  commandHandler: {
    async run(id) {
      // `acme.limits.count` from the core, `limits.count` from a test.
      const command = id.substring(id.indexOf("limits."));
      switch (command) {
        case "limits.count":
          count += 1;
          console.log("count", count);
          return;
        case "limits.loop":
          console.log("looping");
          for (;;) {}
        case "limits.loop-catch":
          try {
            for (;;) {}
          } catch (error) {
            console.log("caught", String(error));
          }
          return;
        case "limits.spin":
          // Tries to catch the interrupt through a promise and to go on inside the jobs of QuickJS: the
          // interrupt is not caught there either.
          console.log("spinning");
          await null;
          for (;;) {
            try {
              await loopForever();
            } catch {}
          }
        case "limits.memory": {
          const parts = [];
          for (;;) parts.push(`${"x".repeat(1 << 20)}${parts.length}`);
        }
        case "limits.recursion":
          deep(0);
          return;
        case "limits.recursion-catch":
          try {
            deep(0);
          } catch (error) {
            console.log("caught", error.name);
          }
          return;
        case "limits.big-argument":
          toolWindows.refresh("x".repeat(4096), undefined);
          return;
        case "limits.engine-memory":
          // The string and its UTF-8 fit the memory of the instance; the copy of Rust for the service does not.
          toolWindows.refresh("ё".repeat(10 << 20), undefined);
          return;
      }
    },
  },
  toolWindowHandler: {
    text(window) {
      return window === "limits.big" ? "z".repeat(4096) : "small";
    },
    event(window, event) {
      console.log("event", window, event.tag);
      for (;;) {}
    },
  },
};
