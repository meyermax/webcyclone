// Overloads, `declare`, `this` parameters, definite assignment, generic calls.
declare const host: unknown;
function pick(value: string): string;
function pick(value: number): number;
function pick(value: string | number): string | number { return value; }
function self(this: { n: number }, k: number): number { return this.n * k; }
let later!: number;
later = pick(3);
const box = new Map<string, number>([["a", later]]);
export const result = `${pick("x")}:${self.call({ n: 2 }, box.get("a")!)}`;
