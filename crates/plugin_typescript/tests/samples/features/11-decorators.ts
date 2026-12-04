// Standard (TC39 2023) decorators.
function logged<T extends (...args: any[]) => any>(target: T, _context: ClassMethodDecoratorContext): T {
  return target;
}
class Greeter {
  @logged
  greet(): string { return "hi"; }
}
export const result = new Greeter().greet();
