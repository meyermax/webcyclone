// A command: inserts today's date at the caret of the active editor.
import { ApiError, documents, type Plugin } from "webcyclone:plugin";
import { isoDate } from "./format.ts";

export default {
  commandHandler: {
    async run(command, _args) {
      if (command !== "acme.date.insert") {
        throw new ApiError({ code: "commands.unknown", message: `no command ${command}` });
      }
      const editor = documents.active();
      if (editor === undefined) {
        throw new ApiError({
          code: "acme.date.no-editor",
          message: "there is no editor to insert the date into",
          fix: "open a file and run the command again",
        });
      }
      await documents.apply([
        {
          path: editor.path,
          version: editor.version,
          edits: [{ range: { start: editor.caret, end: editor.caret }, newText: isoDate(new Date()) }],
        },
      ]);
    },
  },
} satisfies Plugin;
