// `satisfies` is erased.
type Config = { name: string; size: number };
const config = { name: "a", size: 2 } satisfies Config;
export const result = `${config.name}:${config.size}`;
