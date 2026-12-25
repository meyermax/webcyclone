// Loaded into every Node.js process of a debugged run (`NODE_OPTIONS=--require`, docs/decisions/0203): opens the inspector
// at a free port of this computer, tells WebCyclone where, and waits for it before the first line of the program.
'use strict';

const { isMainThread } = require('node:worker_threads');

const folder = process.env.WEBCYCLONE_DEBUGGER;
// npm and the like only start the program: nobody debugs them.
const manager = /[\\/](?:npm-cli|npx-cli|npm|npx|pnpm|pnpx|yarn|yarnpkg|corepack)(?:\.[cm]?js)?$/;

// The debugger of a process has its threads too.
if (folder && isMainThread && !manager.test(process.argv[1] || '')) {
  try {
    // A process that outlives WebCyclone does not wait for it.
    process.kill(Number(process.env.WEBCYCLONE_DEBUGGER_PID), 0);
    const fs = require('node:fs');
    const path = require('node:path');
    const inspector = require('node:inspector');
    // After the end of the session there is no folder: nothing is opened then.
    fs.accessSync(folder);
    if (!inspector.url()) inspector.open(0, '127.0.0.1');
    const name = path.join(folder, String(process.pid));
    const told = {
      url: inspector.url(),
      pid: process.pid,
      parent: process.ppid,
      program: process.argv[1] || '',
    };
    // Whoever finds the file finds all of it.
    fs.writeFileSync(`${name}.part`, JSON.stringify(told), { mode: 0o600 });
    fs.renameSync(`${name}.part`, `${name}.json`);
    inspector.waitForDebugger();
  } catch {
    // The program runs without a debugger.
  }
}
