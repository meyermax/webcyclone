import { fail } from "./lib/fail.js";

export default {
  commandHandler: {
    run(command) {
      if (command === "exception.throw") fail(null);
      if (command === "exception.value") throw "just a string";
    },
  },
};
