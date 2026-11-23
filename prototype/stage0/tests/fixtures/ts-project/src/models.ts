export interface User {
  id: number;
  displayName: string;
  /** Приветствие на языке пользователя. */
  greeting: string;
}

export const гость: User = { id: 0, displayName: "Гость 👤", greeting: "Привет" };
