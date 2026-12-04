// A syntax error: a missing `)` on line 5, column 40 in UTF-16 from 1, after non-ASCII text on the same line.
interface Options { name: string }
export function greet(options: Options): string {
  const prefix: string = "Привет, 🌍";
  return "ё🌍" + prefix + (options.name;
}
