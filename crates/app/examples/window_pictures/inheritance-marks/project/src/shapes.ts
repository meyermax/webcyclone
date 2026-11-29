export interface Shape {
  area(): number;
  perimeter(): number;
  name: string;
}

export class Circle implements Shape {
  constructor(private radius: number) {}
  area(): number { return Math.PI * this.radius ** 2; }
  perimeter(): number { return 2 * Math.PI * this.radius; }
  name = "circle";
}

export abstract class Figure implements Shape {
  abstract area(): number;
  abstract perimeter(): number;
  name = "figure";
  describe(): string { return `${this.name}: ${this.area()}`; }
}

export class Rectangle extends Figure {
  constructor(private width: number, private height: number) { super(); }
  area(): number { return this.width * this.height; }
  perimeter(): number { return 2 * (this.width + this.height); }
  describe(): string { return `rectangle ${this.width}×${this.height}`; }
}

export class Квадрат extends Rectangle {
  constructor(сторона: number) { super(сторона, сторона); }
  describe(): string { return "квадрат"; }
}
