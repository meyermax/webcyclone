'use strict';

const { createRequire } = require('node:module');
const path = require('node:path');
const { say, failure } = require('./said.cjs');

// The Mocha of the project: this file is not in it.
const { reporters } = createRequire(path.join(process.cwd(), 'package.json'))('mocha');

const namesOf = (test) => {
  const names = [];
  for (let one = test; one && !one.root; one = one.parent) names.unshift(one.title);
  return names;
};

module.exports = class extends reporters.Spec {
  constructor(runner, options) {
    super(runner, options);
    const tell = (test, state, error) => {
      say({
        is: 'test',
        file: test.file ?? '',
        names: namesOf(test),
        state,
        ms: test.duration,
        failures: error ? [failure(error)] : [],
      });
    };
    runner.on('test', (test) => tell(test, 'running'));
    runner.on('pass', (test) => tell(test, 'passed'));
    runner.on('fail', (test, error) => tell(test, 'failed', error));
    runner.on('pending', (test) => tell(test, 'skipped'));
    runner.on('end', () => say({ is: 'end' }));
  }
};
