'use strict';

const { say, failure } = require('./said.cjs');

const STATES = { passed: 'passed', skipped: 'skipped', interrupted: 'skipped' };

const tell = (test, more) => {
  // The first ones are the browser and the file.
  const [, browser, , ...names] = test.titlePath();
  const own = browser ? [`[${browser}]`, ...names] : names;
  say({ is: 'test', file: test.location.file, names: own, line: test.location.line, ...more });
};

module.exports = class {
  onTestBegin(test, result) {
    tell(test, { state: 'running', again: result.retry > 0 });
  }

  onTestEnd(test, result) {
    // A test that is expected to fail and fails did what it had to.
    const isExpected = test.outcome() === 'expected' || test.outcome() === 'flaky';
    tell(test, {
      state: result.status === 'skipped' ? 'skipped' : isExpected ? 'passed' : (STATES[result.status] ?? 'failed'),
      ms: result.duration,
      failures: isExpected ? [] : result.errors.map(failure),
      output: [...result.stdout, ...result.stderr].join(''),
    });
  }

  onError(error) {
    say({ is: 'end', failures: [failure(error)] });
  }

  onEnd() {
    say({ is: 'end' });
  }

  printsToStdio() {
    return false;
  }
};
