// The second file of the sample: imported by a relative path (question 9).
export function greet(name) {
  return `Hello, ${name}`;
}

export function describe(value) {
  // Throws a TypeError on line 8, column 16 of this file.
  return value.description.trim();
}
