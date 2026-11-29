import { Shape } from "./shapes";

export class Triangle implements Shape {
  constructor(private a: number, private b: number, private c: number) {}
  area(): number {
    const s = (this.a + this.b + this.c) / 2;
    return Math.sqrt(s * (s - this.a) * (s - this.b) * (s - this.c));
  }
  perimeter(): number { return this.a + this.b + this.c; }
  name = "triangle";
}
