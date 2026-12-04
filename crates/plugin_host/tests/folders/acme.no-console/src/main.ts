import { type CodeAction, type DocumentEvent, type Plugin } from "webcyclone:plugin";

export default {
  documentHandler: {
    event(_event: DocumentEvent): void {},
  },
  languageHandler: {
    codeActions(): CodeAction[] {
      return [];
    },
  },
} satisfies Plugin;
