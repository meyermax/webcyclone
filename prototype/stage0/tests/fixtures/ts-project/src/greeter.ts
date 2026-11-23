import type { User } from "./models";

export const WAVE = "👋";

export function greet(user: User): string {
  return `${user.greeting}, ${user.displayName}! ${WAVE}`;
}

/* 🎉 праздник */ export function приветствовать(имя: string): string {
  return "Привет, " + имя + " " + WAVE;
}
