// Explicit resource management: `using` (ES2026).
const log: string[] = [];
function resource(name: string): Disposable {
  return { [Symbol.dispose]() { log.push(`closed ${name}`); } };
}
function work(): void {
  using a = resource("a");
  log.push("work");
}
work();
export const result = log.join(",");
