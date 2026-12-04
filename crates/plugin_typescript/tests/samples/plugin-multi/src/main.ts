// The entry of a plugin of several files: the SDK, a file without an extension, a folder through its
// `index.ts`, a type-only import with `.ts`, an import written with `.js`.
import { commands, toolWindows } from "webcyclone:plugin";
import { format } from "./util";
import { Store } from "./model";
import type { Item } from "./model/item.ts";
import { label } from "./model/item.js";

const store = new Store();

export async function activate(): Promise<string> {
  const item: Item = { id: "a", title: "Alpha", count: 2 };
  store.add(item);
  commands.execute("acme.sample.refresh", []);
  toolWindows.refresh("acme.sample.items", undefined);
  return format(store.all().map(label));
}
