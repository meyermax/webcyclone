// Changes everything global it can: another plugin sees none of it (PL-17).
globalThis.secret = "of a";
Array.prototype.leak = () => "from a";
Object.prototype.polluted = true;

export default {
  commandHandler: {
    run() {},
  },
};
