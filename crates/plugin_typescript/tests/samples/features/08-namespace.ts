// A namespace with values.
namespace Shapes {
  export const unit = 2;
  export function area(side: number): number { return side * side * unit; }
}
export const result = `${Shapes.area(3)}`;
