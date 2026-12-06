// `start` runs the program, `write` and `closeInput` feed its input, `read` gives its output in parts until
// `exited`. Input and output are bytes: this text is ASCII.
import { documents, notifications, processes, type Plugin } from "webcyclone:plugin";

function bytes(text: string): Uint8Array {
  return Uint8Array.from(text, (c) => c.charCodeAt(0));
}

export default {
  commandHandler: {
    async run(command) {
      if (command !== "author.line-count.count") {
        return;
      }
      const active = documents.active();
      const text = active === undefined ? "" : (documents.text(active.path)?.text ?? "");
      const process = await processes.start("author.line-count.wc", { program: "wc", arguments: ["-l"], environment: [] });
      processes.write(process, bytes(text));
      processes.closeInput(process);
      let output = "";
      for (;;) {
        const part = await processes.read(process);
        if (part.tag === "exited") {
          break;
        }
        if (part.tag === "standard") {
          output += String.fromCharCode(...part.val);
        }
      }
      notifications.show("author.line-count.said", [{ name: "count", value: output.trim() }]);
    },
  },
} satisfies Plugin;
