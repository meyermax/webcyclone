// Старт приложения
import { render } from "./render.js";

const options = { theme: "светлая", retries: 3 };

export async function start(root) {
  for (let attempt = 0; attempt < options.retries; attempt++) {
    try {
      return await render(root, options);
    } catch (error) {
      console.warn(`попытка ${attempt + 1}:`, error?.message ?? error);
    }
  }
  return null;
}
