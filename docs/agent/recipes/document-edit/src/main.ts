import { documents, type Plugin, type Position } from "webcyclone:plugin";

/** The offset of a position in a text whose lines end with "\n". */
function offset(text: string, at: Position): number {
  const lines = text.split("\n");
  let offset = 0;
  for (let line = 0; line < at.line; line++) {
    offset += lines[line].length + 1;
  }
  return offset + at.character;
}

export default {
  commandHandler: {
    async run(command) {
      if (command !== "acme.capitals.capitalize") {
        return;
      }
      const editor = documents.active();
      const current = editor && documents.text(editor.path);
      if (!editor || !current) {
        console.log("no editor");
        return;
      }
      const { start, end } = editor.selection;
      const selected = current.text.slice(offset(current.text, start), offset(current.text, end));
      await documents.apply([
        {
          path: editor.path,
          version: current.version,
          edits: [{ range: editor.selection, newText: selected.toUpperCase() }],
        },
      ]);
      console.log(`capitalized "${selected}" in ${editor.path}`);
    },
  },
} satisfies Plugin;
