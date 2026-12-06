// `search` gets the query of a source and adds results with `search.add`; a result runs a command when chosen.
import { notifications, search, type Plugin } from "webcyclone:plugin";

const bookmarks = [
  { title: "Bookmark: Home Page", url: "https://example.com/" },
  { title: "Bookmark: Docs", url: "https://example.com/docs" },
];

export default {
  searchHandler: {
    search(source, query) {
      const wanted = query.text.toLowerCase();
      const found = bookmarks.filter((bookmark) => bookmark.title.toLowerCase().includes(wanted));
      search.add(
        query.run,
        found.map((bookmark) => ({
          label: bookmark.title,
          matches: [],
          rank: 0,
          target: {
            tag: "command",
            val: {
              command: "author.bookmarks.show",
              arguments: [{ name: "url", value: { tag: "text", val: bookmark.url } }],
            },
          },
        })),
      );
    },
  },
  commandHandler: {
    run(command, args) {
      const url = args.find((arg) => arg.name === "url")?.value;
      if (command === "author.bookmarks.show" && url?.tag === "text") {
        notifications.show("author.bookmarks.chosen", [{ name: "url", value: url.val }]);
      }
    },
  },
} satisfies Plugin;
