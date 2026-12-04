// Imports that a plugin of API 0.4 cannot have.
import { debounce } from "lodash";
import { readFile } from "node:fs";
import { helper } from "./missing";
import { secret } from "../../outside.ts";
export const all = [debounce, readFile, helper, secret];
