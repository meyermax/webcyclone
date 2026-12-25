'use strict';

const { say, failure } = require('./said.cjs');

const STATES = { passed: 'passed', pass: 'passed', failed: 'failed', fail: 'failed', pending: 'running' };

module.exports = class {
  // From Vitest 3 on it tells of every test as it goes.
  onTestModuleStart(module) {
    this.goes = true;
    say({ is: 'file', file: module.moduleId, state: 'running' });
  }

  onTestCaseReady(test) {
    this.case(test, 'running');
  }

  onTestCaseResult(test) {
    this.case(test);
  }

  case(test, state) {
    const names = [test.name];
    for (let above = test.parent; above && above.type === 'suite'; above = above.parent) {
      names.unshift(above.name);
    }
    const result = test.result() ?? {};
    say({
      is: 'test',
      file: test.module.moduleId,
      names,
      state: state ?? (test.options?.mode === 'todo' ? 'todo' : (STATES[result.state] ?? 'skipped')),
      ms: test.diagnostic?.()?.duration,
      line: test.location?.line,
      failures: (result.errors ?? []).map(failure),
    });
  }

  onTestModuleEnd(module) {
    const errors = module.errors?.() ?? [];
    say({
      is: 'file',
      file: module.moduleId,
      state: module.ok?.() === false ? 'failed' : 'passed',
      ms: module.diagnostic?.()?.duration,
      failures: errors.map(failure),
    });
  }

  onTestRunEnd(_modules, errors) {
    this.end(errors);
  }

  // Before Vitest 3: everything at the end, and what is known by then in between.
  onFinished(files = [], errors = []) {
    if (this.goes) return;
    for (const file of files) this.file(file);
    this.end(errors);
  }

  file(file) {
    const walk = (task, names) => {
      if (task.type === 'suite') {
        for (const below of task.tasks ?? []) walk(below, [...names, task.name]);
        return;
      }
      const result = task.result ?? {};
      say({
        is: 'test',
        file: file.filepath,
        names: [...names, task.name],
        state: task.mode === 'todo' ? 'todo' : (STATES[result.state] ?? 'skipped'),
        ms: result.duration,
        line: task.location?.line,
        failures: (result.errors ?? []).map(failure),
      });
    };
    for (const task of file.tasks ?? []) walk(task, []);
    const result = file.result ?? {};
    say({
      is: 'file',
      file: file.filepath,
      state: STATES[result.state] ?? 'passed',
      ms: result.duration,
      failures: (result.errors ?? []).map(failure),
    });
  }

  end(errors = []) {
    if (this.over) return;
    this.over = true;
    say({ is: 'end', failures: errors.map(failure) });
  }
};
