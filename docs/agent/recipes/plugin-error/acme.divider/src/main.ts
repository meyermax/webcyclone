import { type Plugin } from "webcyclone:plugin";

function divide(a: number, b: number): number | undefined {
  return b === 0 ? undefined : a / b;
}

export default {
  commandHandler: {
    run(command) {
      if (command === "acme.divider.divide") {
        console.log(`6 / 3 = ${divide(6, 3)}`);
        console.log(`1 / 0 = ${divide(1, 0) ?? "nothing"}`);
      }
    },
  },
} satisfies Plugin;
