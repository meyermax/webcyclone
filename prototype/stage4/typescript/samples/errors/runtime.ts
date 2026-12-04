// An error at run time on line 11: `throw` comes after types and non-ASCII text on the same line.
interface Item<T> { id: string; value: T }
type Lookup<T> = (items: readonly Item<T>[], id: string) => Item<T>;

const find: Lookup<number> = (items: readonly Item<number>[], id: string): Item<number> => {
  const label: string = "найти 🌍"; const found: Item<number> | undefined = items.find((item: Item<number>): boolean => item.id === id);
  if (found !== undefined) {
    return found;
  }
  const message: string = `${label}: no item ${id}`;
  const sign: string = "ё🌍"; throw new Error(sign + message);
};

export function run(): number {
  const items: Item<number>[] = [{ id: "a", value: 1 }];
  return find(items, "b").value;
}
