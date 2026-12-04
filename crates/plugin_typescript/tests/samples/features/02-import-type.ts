// `import type` and `export type` are erased.
import type { Helper } from "./02-helper.ts";
export type { Helper };
import { type Other, value } from "./02-helper.ts";
const h: Helper = { name: "h" };
const o: Other = 1;
export const result = `${h.name}:${o}:${value}`;
