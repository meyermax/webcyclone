// Example 3: a diagnostic with a quick fix. Not run by this probe: the format of the plugin folder only.
import { diagnostics, documents, type DocumentEvent, type CodeAction } from "webcyclone:plugin";

export async function event(e: DocumentEvent): Promise<void> {
  if (e.tag === "opened" || e.tag === "changed") {
    const path = e.tag === "opened" ? e.val.path : e.val.path;
    const text = documents.text(path);
    if (text) diagnostics.publish("acme.no-console.checks", path, text.version, scan(text.text));
  }
}

export async function codeActions(): Promise<CodeAction[]> {
  return [];
}

function scan(_text: string) {
  return [];
}
