// Erased declarations between lines that would join without a `;`.
let total = 1
type Unused = string
;[1, 2].forEach((n) => { total += n })
interface Shape { size: number }
(() => { total *= 2 })()
class Box {
  size = 1
  declare kind: string
  ["grow"](): number { return this.size + 1 }
  private static readonly limit?: number
}
const box = new Box()
export const result = `${total}:${box.grow()}`;
