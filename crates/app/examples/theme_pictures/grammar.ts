/**
 * The total of an order, at most MAX_ITEMS items.
 * @param items what is ordered
 * @returns the sum in cents
 */
const MAX_ITEMS = 100;
const Max = 3;
let trueValue = true;
let nothing: string | null = null;
let missing = undefined;
let ready: boolean = false;
// A plain comment.
/* A block comment. */
type Anything = unknown | never | void | any | object | symbol | bigint;

class Base {
  describe(): string {
    return "base";
  }
}

export class Order extends Base {
  private items: number[] = [];

  count(flag: boolean = false): number {
    if (this.items.length >= MAX_ITEMS || flag === false) {
      return super.describe().length;
    }
    return this.items.length;
  }
}
