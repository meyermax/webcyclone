// A wrong name at run time on line 4: a TypeError from the engine itself, not a `throw`.
export function run(): number {
  const settings: { size?: number } | undefined = undefined as { size?: number } | undefined;
  return (settings as unknown as { size: number }).size;
}
