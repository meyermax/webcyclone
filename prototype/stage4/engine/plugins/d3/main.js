// The sample of the probe for variant D3 (Javy). One file: Javy has no module loader, a plugin of several
// files is bundled first. Javy evaluates the module again on every call: only the global object keeps state.
const VERSION = "v1";

function greet(name) {
  return `Hello, ${name}`;
}

function describe(value) {
  return value.description.trim();
}

globalThis.calls = globalThis.calls ?? 0;
let moduleCalls = 0;
const console = { log: (...values) => webcyclone.log(values.map(String).join(" ")) };

function handle(command, args) {
  globalThis.calls += 1;
  moduleCalls += 1;
  switch (command) {
    case "hello": {
      const name = webcyclone.call("answer", "name");
      const text = webcyclone.call("slowRead", "README.md");
      return `${greet(name)}; ${text.length} characters`;
    }
    case "noop":
      return "";
    case "version":
      return VERSION;
    case "count":
      return `${moduleCalls}/${globalThis.calls}`;
    case "echo":
      return JSON.stringify(args);
    case "loop":
      while (true) {}
    case "alloc-catch":
      try {
        const keep = [];
        for (;;) keep.push(new Array(1 << 16).fill(1));
      } catch (error) {
        return `caught ${error}`;
      }
    case "recurse-catch": {
      const deep = (depth) => deep(depth + 1) + 1;
      try {
        return String(deep(0));
      } catch (error) {
        return `caught ${error}`;
      }
    }
    case "throw":
      return describe(null);
    case "log":
      console.log("hello", 42);
      return "logged";
    default:
      throw new Error(`unknown command ${command}`);
  }
}

export function run() {
  const { command, args } = JSON.parse(webcyclone.input());
  try {
    webcyclone.output(JSON.stringify({ ok: handle(command, args) }));
  } catch (error) {
    webcyclone.output(JSON.stringify({ error: { message: String(error), stack: error?.stack ?? "" } }));
  }
}

export function noop() {}
