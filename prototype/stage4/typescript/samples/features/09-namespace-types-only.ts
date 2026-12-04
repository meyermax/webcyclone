// A namespace with types only: erasable.
namespace Api {
  export interface Item { id: string }
}
declare namespace Ambient { const x: number }
const item: Api.Item = { id: "i" };
export const result = item.id;
