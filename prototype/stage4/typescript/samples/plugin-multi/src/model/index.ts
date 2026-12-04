import type { Item } from "./item.ts";
export { label } from "./item.ts";

export class Store {
  #items: Item[] = [];
  add(item: Item): void {
    this.#items.push(item);
  }
  all(): readonly Item[] {
    return this.#items;
  }
}
