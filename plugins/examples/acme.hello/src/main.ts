// Example 1: a command. Its title, keys, item of the menu, notification and setting are in plugin.toml; this file
// runs when the command is run for the first time, and `commandHandler.run` at each run.
import { ApiError, notifications, settings, storage, type Plugin } from "webcyclone:plugin";

const GREET = "acme.hello.greet";
const GREETING = "acme.hello.greeting";
const NAME = "acme.hello.name";
/** The number of greetings, in the store of the plugin that every project of the user shares (PL-13). */
const COUNT = "greetings";

/** The greetings so far: what the store said, or the count of this run when the store fails. */
let counted = 0;

/** Whom to greet: the setting, `world` unless the user wrote another name in the settings. */
function name(): string {
  const value = settings.get(NAME);
  // The core keeps a setting of the kind its plugin.toml says: `text`.
  return value.tag === "text" ? value.val : String(value.val);
}

/** What a log line says about an error of a service. */
function reason(error: unknown): string {
  return error instanceof ApiError ? `${error.code}: ${error.message}` : String(error);
}

/**
 * The number of this greeting. The store is in memory: `get` and `set` do not wait for the disk, the core writes
 * the file later. When it fails — its file is broken, the disk refuses — the plugin greets anyway and counts in
 * memory; its log says why.
 */
function next(): number {
  try {
    const stored = Number(storage.get("global", COUNT) ?? "0");
    counted = Number.isSafeInteger(stored) ? stored : 0;
  } catch (error) {
    console.warn(`the greetings are counted in memory, the store is not read: ${reason(error)}`);
  }
  counted += 1;
  try {
    storage.set("global", COUNT, String(counted));
  } catch (error) {
    console.warn(`the greeting number ${counted} is not kept: ${reason(error)}`);
  }
  return counted;
}

export default {
  commandHandler: {
    run(command) {
      if (command !== GREET) {
        // Only the commands of plugin.toml come here: a new one needs its code.
        throw new ApiError({
          code: "acme.hello.unknown-command",
          message: `the plugin has no code for the command ${command}`,
          fix: "handle the command in src/main.ts",
        });
      }
      notifications.show(GREETING, [
        { name: "name", value: name() },
        { name: "count", value: String(next()) },
      ]);
    },
  },
} satisfies Plugin;
