export function describe(count: number): string {
  return count === 1 ? "one argument" : `${count} arguments`;
}
