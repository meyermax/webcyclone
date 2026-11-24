// A file for the example of the shell.

interface Greeting {
  name: string;
  times?: number;
}

/** Repeats the name; `times` is 1 when it is absent. */
export function greet({ name, times = 1 }: Greeting): string {
  return Array.from({ length: times }, (_, index) => `${index + 1}: hello, ${name}`).join("\n");
}

console.log(greet({ name: "мир 👋", times: 3 }));
