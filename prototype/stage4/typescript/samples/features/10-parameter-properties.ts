// Parameter properties: the constructor assigns fields.
class Point {
  constructor(public x: number, private readonly y: number) {}
  sum(): number { return this.x + this.y; }
}
export const result = `${new Point(1, 2).sum()}`;
