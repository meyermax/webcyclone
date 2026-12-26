'use strict';

const { say, failure } = require('./said.cjs');

const STATES = { passed: 'passed', skipped: 'skipped', interrupted: 'skipped' };

const tell = (test, more) => {
  // The first ones are the browser and the file.
  const [, browser, , ...names] = test.titlePath();
  const own = browser ? [`[${browser}]`, ...names] : names;
  say({ is: 'test', file: test.location.file, names: own, line: test.location.line, ...more });
};

// The steps that failed, from the outermost one in: what the test did when it went wrong.
const failedSteps = (steps) => {
  const failed = steps.find((step) => step.error);
  return failed ? [failed, ...failedSteps(failed.steps)] : [];
};

// The steps stand before the frames of the stack, the innermost one first: its line is where the person begins to look.
const withSteps = (failure, steps) => {
  const frames = failedSteps(steps)
    .filter((step) => step.location)
    .map(({ title, location: at }) => `    at step ${title.replace(/\s+/g, ' ')} (${at.file}:${at.line}:${at.column})`)
    .reverse();
  if (frames.length === 0) return failure;
  const lines = (failure.stack ?? '').split('\n');
  const first = lines.findIndex((line) => /^\s*at /.test(line));
  lines.splice(first < 0 ? lines.length : first, 0, ...frames);
  return { ...failure, stack: lines.join('\n') };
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
      failures: isExpected
        ? []
        : result.errors.map((error, at) => (at === 0 ? withSteps(failure(error), result.steps ?? []) : failure(error))),
      // What is a file: a trace, a picture of the page, a video.
      attachments: (result.attachments ?? []).filter(({ path }) => path).map(({ name, path }) => ({ name, path })),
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
