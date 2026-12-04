// A TypeScript enum: a runtime construct, not only a type.
enum Color { Red, Green = "green", Blue = 4 }
export const result = `${Color.Red}:${Color.Green}:${Color[4]}`;
