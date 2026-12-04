// Work that never reaches the interrupt handler of QuickJS: the Rust code of the engine converts a long array
// of numbers for a service, without calling JavaScript. Only the epoch stops it.
import { processes } from "webcyclone:plugin";

const data = new Array(3000000).fill(0);
let count = 0;

export default {
  commandHandler: {
    run(command) {
      if (command === "convert.write") processes.write(1, data);
      count += 1;
      console.log("count", count);
    },
  },
};
