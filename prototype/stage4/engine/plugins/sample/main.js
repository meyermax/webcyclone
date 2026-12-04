// The sample plugin of the probe (question 1). The handlers are the functions that the main module exports:
// `run(command, args)` for `command-handler.run`, `event(event)` for `document-handler.event`.
import { answer, slowRead } from "webcyclone";
import { greet, describe } from "./lib/text.js";

// The version that hot reload changes (question 7).
const VERSION = "v1";

// State of the module and of the global object: another plugin must not see it (PL-17).
let calls = 0;
let lastEvent = "none";

export async function run(command, args) {
  calls += 1;
  const argument = (index) => args[index]?.value?.val;
  switch (command) {
    case "hello": {
      // A service that answers from memory and a slow one (100 ms).
      const name = answer("name");
      const text = await slowRead("README.md");
      return `${greet(name)}; ${text.length} characters`;
    }
    case "noop":
      return "";
    case "version":
      return VERSION;
    case "count":
      globalThis.counter = (globalThis.counter ?? 0) + 1;
      return `${calls}/${globalThis.counter}`;
    case "set-global":
      globalThis.secret = argument(0);
      return "set";
    case "get-global":
      return String(globalThis.secret);
    case "echo":
      return JSON.stringify(args);
    case "last-event":
      return lastEvent;
    case "loop":
      while (true) {}
    case "loop-catch":
      // Tries to swallow the interrupt.
      for (;;) {
        try {
          while (true) {}
        } catch (error) {
          lastEvent = `caught ${error}`;
        }
      }
    case "alloc": {
      const keep = [];
      for (;;) keep.push(new Array(1 << 16).fill(calls));
    }
    case "alloc-catch": {
      // Tries to survive running out of memory.
      try {
        const keep = [];
        for (;;) keep.push(new Array(1 << 16).fill(calls));
      } catch (error) {
        return `caught ${error}`;
      }
    }
    case "recurse": {
      const deep = (depth) => deep(depth + 1) + 1;
      return String(deep(0));
    }
    case "recurse-catch": {
      const deep = (depth) => deep(depth + 1) + 1;
      try {
        return String(deep(0));
      } catch (error) {
        return `caught ${error}`;
      }
    }
    case "big":
      return "x".repeat(argument(0) ?? 100 * 1024 * 1024);
    case "throw":
      return describe(null);
    case "throw-api":
      throw { code: "sample.refused", place: "plugin sample", message: "it says no", expected: "yes", fix: "ask again" };
    case "log":
      console.log("hello", 42, { list: [1, 2] });
      console.warn(new Error("a warning"));
      return "logged";
    default:
      throw new Error(`unknown command ${command}`);
  }
}

export async function event(event) {
  switch (event.tag) {
    case "changed":
      lastEvent = `changed ${event.val.path} ${event.val.previousVersion}->${event.val.version}, ` +
        `${event.val.edits === undefined ? "no edits" : JSON.stringify(event.val.edits)}`;
      break;
    case "lost":
      lastEvent = "lost";
      break;
    default:
      lastEvent = `${event.tag} ${JSON.stringify(event.val)}`;
  }
}
