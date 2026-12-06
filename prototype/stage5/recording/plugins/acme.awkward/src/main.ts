// The commands of the probe: each does one thing that does not repeat, or that a recording must not keep, and
// says what it got with `notifications.show`, so that it is a call of a service in the recording.
import {
  ApiError,
  background,
  clipboard,
  documents,
  notifications,
  project,
  secrets,
  settings,
  storage,
  type Plugin,
} from "webcyclone:plugin";

const SAID = "acme.awkward.said";

/** Read when the module loads: a call of a service at the top level, before any handler. */
const word = settings.get("acme.awkward.word");

function say(what: string, value: string): void {
  notifications.show(SAID, [
    { name: "what", value: what },
    { name: "value", value },
  ]);
}

/** A number in [0, 1), as a text with a fixed length. */
function fixed(value: number): string {
  return value.toFixed(12);
}

export default {
  commandHandler: {
    async run(command, args) {
      switch (command) {
        case "acme.awkward.time": {
          // Two clocks: the wall clock and the monotonic one.
          say("now", String(Date.now()));
          say("since start", String(Math.round(performance.now())));
          return;
        }
        case "acme.awkward.random":
          say("random", fixed(Math.random()));
          return;
        case "acme.awkward.parallel": {
          // Three calls at once: the order they end in is the order of the disk.
          const paths = ["src/a.ts", "src/b.ts", "src/c.ts"];
          const texts = await Promise.all(paths.map((path) => documents.read(path)));
          say("lengths", texts.map((text) => String(text.length)).join(","));
          return;
        }
        case "acme.awkward.race": {
          // Two waits at once, each says when it ends: the shorter one first, when the time is real.
          await Promise.all([
            background.sleep(30).then(() => say("waited", "30 ms")),
            background.sleep(5).then(() => say("waited", "5 ms")),
          ]);
          return;
        }
        case "acme.awkward.paths": {
          // The absolute path of the project is another one when the recording is replayed.
          const root = await project.root();
          say("root", root);
          const text = await documents.read(`${root}/src/a.ts`);
          say("read by its absolute path", String(text.length));
          return;
        }
        case "acme.awkward.versions": {
          // The version of a document is a number of the core: it goes back into an edit.
          for (const document of documents.openDocuments()) {
            const text = documents.text(document.path);
            if (text === undefined) {
              continue;
            }
            await documents.apply([
              { path: document.path, version: text.version, edits: [{ range: { start: { line: 0, character: 0 }, end: { line: 0, character: 0 } }, newText: "// seen\n" }] },
            ]);
            say("version", `${document.path} ${text.version}`);
          }
          return;
        }
        case "acme.awkward.order": {
          for (const key of ["b", "a", "c"]) {
            storage.set("global", key, key.toUpperCase());
          }
          const keys = storage.keys("global", "");
          const object: Record<string, number> = { b: 1, a: 2, 10: 3, 2: 4 };
          say("keys", `${keys.join(",")} | ${Object.keys(object).join(",")} | ${[...new Set(["z", "y", "z"])].join(",")}`);
          return;
        }
        case "acme.awkward.big": {
          const text = await documents.read("big.txt");
          say("big", `${text.length} characters, ${text.split("\n").length} lines`);
          say("echo", text.slice(0, 100_000));
          return;
        }
        case "acme.awkward.secret": {
          const token = await secrets.get("token");
          if (token === undefined) {
            await secrets.set("token", "a-new-token-made-by-the-plugin");
            return;
          }
          // The secret goes out through other services: a notification, the store of the plugin.
          say("authorization", `Bearer ${token}`);
          storage.set("global", "copy of the token", token);
          say("its first four characters", token.slice(0, 4));
          return;
        }
        case "acme.awkward.clipboard": {
          const text = (await clipboard.readText()) ?? "";
          await clipboard.writeText(text.toUpperCase());
          say("clipboard", `${text.length} characters: ${text}`);
          return;
        }
        case "acme.awkward.outside": {
          const path = args.find((arg) => arg.name === "path")?.value;
          if (path?.tag !== "text") {
            return;
          }
          const text = await documents.read(path.val);
          say("outside", `${text.length} characters`);
          say("its first line", text.split("\n")[0] ?? "");
          return;
        }
        case "acme.awkward.sleep":
          await background.sleep(200);
          say("slept", "200 ms");
          return;
        case "acme.awkward.peek": {
          // What the plugin may not read: the check removes it from the answer.
          const text = documents.text("src/a.ts");
          say("peek", text === undefined ? "nothing" : text.text);
          return;
        }
        case "acme.awkward.throw": {
          const missing: { value?: { deep: string } } = {};
          say("never", missing.value!.deep);
          return;
        }
        default:
          throw new ApiError({ code: "acme.awkward.unknown-command", message: `no code for ${command}`, fix: "add it to src/main.ts" });
      }
    },
  },
  settingsHandler: {
    changed() {
      say("word at load", word.tag === "text" ? word.val : String(word.val));
    },
  },
} satisfies Plugin;
