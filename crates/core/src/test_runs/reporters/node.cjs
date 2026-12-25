'use strict';

const path = require('node:path');
const { say, failure } = require('./said.cjs');

// The tests come in the order of the file, a suite before what is in it and again after it.
module.exports = async function* tell(events) {
  const names = [];
  // What the files write, by their paths. The newer versions name a file from the directory of the run, and whole as
  // `entryFile`.
  const written = new Map();
  const whole = (file) => path.resolve(file);
  for await (const { type, data } of events) {
    if (type === 'test:stderr' || type === 'test:stdout') {
      const file = whole(data.entryFile ?? data.file);
      written.set(file, `${written.get(file) ?? ''}${data.message}`);
      continue;
    }
    // Of a file: the one of the whole run names none.
    if (type === 'test:summary' && data.file) {
      const state = data.success ? 'passed' : 'failed';
      say({ is: 'file', file: data.file, state, ms: data.duration_ms, output: written.get(whole(data.file)) });
      continue;
    }
    if (type !== 'test:start' && type !== 'test:pass' && type !== 'test:fail') continue;
    names.length = data.nesting;
    names[data.nesting] = data.name;
    const file = data.file ?? '';
    // A file is a test of its own for older versions.
    if (data.nesting === 0 && file && data.name && file.endsWith(data.name)) {
      if (type === 'test:fail') {
        const error = data.details?.error;
        const failures = [failure(error?.cause ?? error)];
        say({ is: 'file', file, state: 'failed', failures, output: written.get(whole(file)) });
      }
      names.length = 0;
      continue;
    }
    const isSuite = data.details?.type === 'suite';
    if (type === 'test:start') {
      say({ is: 'test', file, names, state: 'running', line: data.line });
      continue;
    }
    const error = data.details?.error;
    const isOver = data.skip === undefined && data.todo === undefined;
    say({
      is: isSuite ? 'suite' : 'test',
      file,
      names,
      state: data.skip !== undefined ? 'skipped' : data.todo !== undefined ? 'todo' : type === 'test:pass' ? 'passed' : 'failed',
      ms: data.details?.duration_ms,
      line: data.line,
      // A suite fails with its tests: they say why.
      failures: type === 'test:fail' && isOver && !isSuite ? [failure(error?.cause ?? error)] : [],
    });
  }
  say({ is: 'end' });
};
