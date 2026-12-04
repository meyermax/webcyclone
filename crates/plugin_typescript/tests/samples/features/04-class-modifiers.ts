// Modifiers that are only types: `private`, `readonly`, `abstract`, `override`, `declare`, `implements`.
interface Named { name(): string }
abstract class Base implements Named {
  protected readonly prefix: string = "b";
  declare tag: string;
  abstract name(): string;
}
class Leaf extends Base {
  private count = 1;
  override name(): string { return `${this.prefix}${this.count}`; }
}
export const result = new Leaf().name();
