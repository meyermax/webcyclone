export interface Item {
  id: string;
  title: string;
  count: number;
}

export function label(item: Item): string {
  return `${item.title} (${item.count})`;
}
