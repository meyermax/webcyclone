// Plain annotations, generics, interfaces, type aliases, `as`, `!`, optional members.
interface Point { x: number; y?: number }
type Pair<T> = [T, T];
function sum<T extends Point>(points: readonly T[], scale: number = 1): number {
  let total: number = 0;
  for (const p of points) total += (p.x + (p.y ?? 0)) * scale;
  return total as number;
}
const pair: Pair<string> = ["a", "b"];
const first = pair[0]!;
export const result = `${sum([{ x: 1 }, { x: 2, y: 3 }])}:${first}`;
