// Auto-accessors (`accessor` keyword, decorators proposal).
class Counter {
  accessor count: number = 1;
}
export const result = `${new Counter().count}`;
