'use strict';

const { say, failure } = require('./said.cjs');

const STATES = { passed: 'passed', failed: 'failed', todo: 'todo' };

module.exports = class {
  constructor() {
    this.told = new Set();
  }

  onTestFileStart(test) {
    say({ is: 'file', file: test.path, state: 'running' });
  }

  onTestCaseStart(test, info) {
    const names = [...info.ancestorTitles, info.title];
    say({ is: 'test', file: test.path, names, state: 'running' });
  }

  onTestCaseResult(test, result) {
    this.told.add(`${test.path}\n${result.fullName}`);
    this.test(test, result);
  }

  test(test, result) {
    const details = result.failureDetails ?? [];
    const failures = (result.failureMessages ?? []).map((message, at) => {
      const { stack, ...known } = failure(details[at] ?? message);
      // The words of the message have the stack too, with the lines of the source as the program maps them.
      return { ...known, stack: stack || message };
    });
    say({
      is: 'test',
      file: test.path,
      names: [...result.ancestorTitles, result.title],
      state: STATES[result.status] ?? 'skipped',
      ms: result.duration ?? undefined,
      line: result.location?.line,
      failures,
    });
  }

  onTestFileResult(test, results) {
    // Older versions tell of the tests only here; what was told before is not told again.
    for (const result of results.testResults) {
      if (!this.told.has(`${test.path}\n${result.fullName}`)) this.test(test, result);
    }
    const output = (results.console ?? []).map(({ message }) => message).join('\n');
    const error = results.testExecError;
    const time = results.perfStats;
    say({
      is: 'file',
      file: test.path,
      state: error || results.numFailingTests > 0 ? 'failed' : 'passed',
      ms: time && time.end - time.start,
      failures: error ? [failure(error)] : [],
      output,
      snapshots: results.snapshot?.unmatched || undefined,
    });
  }

  onRunComplete() {
    say({ is: 'end' });
  }

  getLastError() {}
};
