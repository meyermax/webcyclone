import { documents, toolWindows, type Plugin } from "webcyclone:plugin";

/** Says what became of reading a file of the project: its text, or the code of the error. */
async function read(): Promise<string> {
  try {
    return `read ${((await documents.read("notes.txt")) ?? "").trim()}`;
  } catch (error) {
    return `caught ${(error as { code: string }).code}`;
  }
}

export default {
  commandHandler: {
    async run(): Promise<void> {
      toolWindows.refresh(`file: ${await read()}`, undefined);
    },
  },
} satisfies Plugin;
