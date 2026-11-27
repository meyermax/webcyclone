// Цена со скидкой 🚀
import { log } from "./журнал";

export interface Товар {
  name: string;
  price: number;
}

export function total(items: Товар[], discount = 0.1): string {
  const sum = items.reduce((a, item) => a + item.price, 0);
  return `итого ${sum * (1 - discount)} ✅`;
}

/* Блок
   на двух строках */
const pattern = /[a-z]+\d*/u;
class Cart extends Array<Товар> {
  #owner = "сыр";
}
