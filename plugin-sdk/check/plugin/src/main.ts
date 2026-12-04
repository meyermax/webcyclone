// A plugin that uses the declarations the way the examples of stage 4 will: a command, a tool window with a
// list and a text, a listener of documents, settings, an error of its own. `scripts/check-plugin-sdk.sh` checks it
// with tsc and checks that mistakes in it are errors.
import {
  ApiError,
  documents,
  settings,
  toolWindows,
  apiVersion,
  type DocumentEvent,
  type ListItem,
  type Plugin,
  type Value,
} from "webcyclone:plugin";
import { describe } from "./describe.ts";

const items: ListItem[] = [];

function text(value: Value): string {
  switch (value.tag) {
    case "text":
      return value.val;
    case "texts":
      return value.val.join(", ");
    case "integer":
    case "number":
      return String(value.val);
    case "boolean":
      return value.val ? "yes" : "no";
  }
}

export default {
  commandHandler: {
    async run(command, args) {
      if (command === "acme.sample.fail") {
        throw new ApiError({ code: "acme.failed", message: "asked to fail", fix: "do not ask" });
      }
      const name = text(settings.get("acme.sample.name"));
      const active = documents.active();
      if (active !== undefined) {
        const read = await documents.read(active.path);
        await documents.apply([
          {
            path: active.path,
            version: active.version,
            edits: [{ range: { start: active.caret, end: active.caret }, newText: `${name} ${read.length}` }],
          },
        ]);
      }
      items.push({ id: String(items.length), label: { tag: "data", val: describe(args.length) }, matches: [] });
      toolWindows.refresh("acme.sample.list", undefined);
    },
  },
  toolWindowHandler: {
    listItems: () => items,
    text: async (window) => `${window} ${apiVersion}`,
  },
  documentHandler: {
    event(event: DocumentEvent) {
      if (event.tag === "changed") console.log(event.val.path, event.val.edits?.length ?? 0);
      if (event.tag === "lost") console.log("lost");
    },
  },
} satisfies Plugin;
