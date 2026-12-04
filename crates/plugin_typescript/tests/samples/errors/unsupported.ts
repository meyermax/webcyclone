// Constructs that need more than erasing types: an enum on line 3, a parameter property on line 6.
import type { Item } from "./types.ts";
export enum Mode { Fast, Safe }

export class Cache {
  constructor(private readonly items: Item[]) {}
  size(): number { return this.items.length; }
}
