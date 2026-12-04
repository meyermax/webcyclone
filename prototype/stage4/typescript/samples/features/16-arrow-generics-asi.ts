// Places where erasing types needs care: an arrow with a return type on its own line, generic
// arrows, a type argument list before a call, a line that starts with a type and then `(`.
const f = (a: number):
  number => a + 1;
const g = <T,>(x: T): T => x;
const n = g<number>(f(1))
type Unused = string
;(() => {})();
let v = n as
  number;
export const result = `${v}`;
