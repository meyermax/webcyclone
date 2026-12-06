// `search` adds what it finds with `search.add` and ends when there is no more; the answer of `add` says whether
// more are needed.
import { search, type Plugin, type SearchResult } from "webcyclone:plugin";

const terms = [
  { term: "API", line: 2 },
  { term: "Plugin", line: 5 },
];

export default {
  searchHandler: {
    search(source, query) {
      const wanted = query.text.toLowerCase();
      const found: SearchResult[] = terms
        .filter((entry) => entry.term.toLowerCase().includes(wanted))
        .map((entry) => ({
          label: entry.term,
          matches: [],
          detail: "GLOSSARY.md",
          icon: { tag: "symbol", val: "constant" },
          rank: 0,
          target: {
            tag: "location",
            val: { path: "GLOSSARY.md", range: { start: { line: entry.line, character: 0 }, end: { line: entry.line, character: 0 } } },
          },
        }));
      search.add(query.run, found);
    },
  },
} satisfies Plugin;
