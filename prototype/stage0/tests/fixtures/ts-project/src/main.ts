import { greet, приветствовать, WAVE } from "./greeter";
import { гость, type User } from "./models";

const admin: User = { id: 1, displayName: "Админ 🛠️", greeting: "Здравствуйте" };

// The calls below stand after non-ASCII text on the same line.
const a = "😀 привет"; const message = greet(admin);
const b = /* 👩‍💻 кириллица */ приветствовать(гость.displayName);

console.log(a, message, b, WAVE);
