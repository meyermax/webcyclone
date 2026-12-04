// A const enum: inlined by the type checker, a runtime object otherwise.
const enum Size { Small = 1, Large = 2 }
export const result = `${Size.Small + Size.Large}`;
