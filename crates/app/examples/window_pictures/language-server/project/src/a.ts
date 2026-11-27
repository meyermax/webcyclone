// Модуль с кириллицей и эмодзи 😀
/** Приветствует человека по имени. */
export function приветствовать(имя: string): string {
  return `😀 привет, ${имя}!`;
}
export const приветствие = "привет";
export interface Фигура { площадь(): number }
export class Круг implements Фигура { площадь() { return 3; } }
