// `search.add` gives results to the run of the query; it answers false when no more are needed.
import { documents, search, type Plugin, type SearchResult } from "webcyclone:plugin";

export default {
  searchHandler: {
    search(source, query) {
      if (query.text.toLowerCase() !== "todo") {
        return;
      }
      for (const document of documents.openDocuments()) {
        const text = documents.text(document.path);
        const results: SearchResult[] = [];
        (text?.text ?? "").split("\n").forEach((line, index) => {
          const at = line.indexOf("TODO");
          if (at >= 0) {
            results.push({
              label: line.trim(),
              matches: [],
              detail: document.path,
              rank: 0,
              target: { tag: "location", val: { path: document.path, range: { start: { line: index, character: at }, end: { line: index, character: at + 4 } } } },
            });
          }
        });
        if (!search.add(query.run, results)) {
          return;
        }
      }
    },
  },
} satisfies Plugin;
