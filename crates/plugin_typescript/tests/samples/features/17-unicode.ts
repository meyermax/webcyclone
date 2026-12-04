// Non-ASCII text inside types and code: positions after it must stay right.
type Привет = "мир" | "🌍";
const greeting: Привет = "🌍";
export const result = `${greeting}:${"ё".length}`;
