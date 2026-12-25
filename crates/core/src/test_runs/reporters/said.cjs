// How the reporters of WebCyclone say what happens: an object of JSON a line, at the end of the file that the run gave
// (R14, docs/decisions/0204). The program itself goes on writing to the console what it writes without them.
'use strict';

const fs = require('node:fs');
const util = require('node:util');

const LONGEST = 200000;
const to = process.env.WEBCYCLONE_TESTS;

const cut = (text) => (text.length > LONGEST ? `${text.slice(0, LONGEST)}…` : text);

// A value as a person compares it: a text as it is, anything else with its keys in one order.
const shown = (value) => {
  if (typeof value === 'string') return cut(value);
  const options = { depth: 20, sorted: true, breakLength: 80, compact: false, maxArrayLength: 1000 };
  return cut(util.inspect(value, options));
};

exports.say = (event) => {
  if (!to) return;
  try {
    fs.appendFileSync(to, `${JSON.stringify(event)}\n`);
  } catch {
    // The run was stopped and its folder is gone.
  }
};

// Why a test failed, out of what its framework has for it.
exports.failure = (error) => {
  if (error === null || typeof error !== 'object') return { message: cut(String(error)) };
  // Jest has the values of an `expect` in the result of its matcher.
  const values = error.matcherResult ?? error;
  const failure = {
    message: cut(String(error.message ?? error.value ?? util.inspect(error))),
    stack: cut(String(error.stack ?? '')),
  };
  if ('expected' in values && 'actual' in values && values.expected !== values.actual) {
    failure.expected = shown(values.expected);
    failure.actual = shown(values.actual);
  }
  return failure;
};
