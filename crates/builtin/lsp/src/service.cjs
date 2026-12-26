// The checks and the formatters of the project in one process of Node.js that stays (docs/decisions/0209): to load ESLint
// with its plugins takes a second or more, to ask it again takes some milliseconds. A line of the input is a question, a
// line of the output is its answer, both JSON. What the configuration of the project writes goes to the errors.
'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { createRequire } = require('node:module');
const { pathToFileURL } = require('node:url');

const write = process.stdout.write.bind(process.stdout);
process.stdout.write = process.stderr.write.bind(process.stderr);

const is = (...parts) => fs.existsSync(path.join(...parts));

// The directories from the one of the file up to the root of the project.
function* above(file, root) {
  for (let at = path.dirname(file); ; at = path.dirname(at)) {
    yield at;
    if (at === root || !at.startsWith(root + path.sep)) return;
  }
}

// The package of the nearest `node_modules`; nothing from outside of the project.
function nearest(name, file, root) {
  for (const at of above(file, root)) {
    const found = path.join(at, 'node_modules', name);
    if (is(found, 'package.json')) return found;
  }
}

function failed(code, message, more) {
  return Object.assign(new Error(message), { told: code, more });
}

const read = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));

function packageOf(name, asked) {
  const found = asked.package || nearest(name, asked.file, asked.root);
  if (!found || !is(found, 'package.json')) throw failed('no-package', `there is no package ${name}`);
  const { version } = read(path.join(found, 'package.json'));
  return { found, version, major: Number.parseInt(version, 10), load: createRequire(path.join(found, 'package.json')) };
}

const kept = new Map();
// What takes long to make is made once.
function once(key, make) {
  if (!kept.has(key)) kept.set(key, make());
  return kept.get(key);
}

const entryOf = (it) => (typeof it === 'string' ? it : it && (entryOf(it.import) ?? entryOf(it.node) ?? entryOf(it.default)));
const OF_A_MODULE = ['ERR_REQUIRE_ESM', 'ERR_REQUIRE_ASYNC_MODULE', 'ERR_PACKAGE_PATH_NOT_EXPORTED', 'MODULE_NOT_FOUND'];

// What a package gives, whether it is written with `require` or with `import`.
async function bring({ found, load }) {
  try {
    return load(found);
  } catch (error) {
    if (!OF_A_MODULE.includes(error?.code)) throw error;
    const { exports, module, main } = read(path.join(found, 'package.json'));
    const entry = entryOf(exports?.['.'] ?? exports) ?? module ?? main ?? 'index.js';
    const loaded = await import(pathToFileURL(path.join(found, entry)).href);
    return loaded.default ?? loaded;
  }
}

// The nearest file with one of the names, or a package.json that has what is looked for.
function configuration({ file, root }, names, has) {
  for (const at of above(file, root)) {
    const name = names.find((name) => is(at, name));
    if (name) return path.join(at, name);
    const own = path.join(at, 'package.json');
    if (has && is(own) && has(read(own))) return own;
  }
}

const FLAT = ['js', 'mjs', 'cjs', 'ts', 'mts', 'cts'].map((extension) => `eslint.config.${extension}`);
const OLD = ['', '.js', '.cjs', '.yaml', '.yml', '.json'].map((extension) => `.eslintrc${extension}`);

async function checkerOf(asked) {
  const { found, version, major, load } = packageOf('eslint', asked);
  // It works in the directory of its configuration.
  const own = configuration(asked, [...FLAT, ...OLD], (project) => project.eslintConfig);
  if (!own && !asked.config) throw failed('no-config', 'the project has no configuration of ESLint');
  const directory = own ? path.dirname(own) : asked.root;
  const config = asked.config || own;
  const isNew = path.basename(config).startsWith('eslint.config.');
  const isFlat = major >= 9 ? major >= 10 || process.env.ESLINT_USE_FLAT_CONFIG !== 'false' : isNew;
  const key = JSON.stringify([found, directory, isFlat, asked.config, asked.fix]);
  const checker = await once(key, async () => {
    const api = load(found);
    let Checker = api.ESLint;
    if (api.loadESLint) Checker = await api.loadESLint({ useFlatConfig: isFlat });
    else if (isFlat) Checker = load('eslint/use-at-your-own-risk').FlatESLint;
    if (!Checker) throw failed('no-package', `ESLint ${version} is too old: 7 or newer is needed`);
    return new Checker({
      cwd: directory,
      fix: Boolean(asked.fix),
      ...(asked.config ? { overrideConfigFile: asked.config } : {}),
    });
  });
  process.chdir(directory);
  return { checker, version, config };
}

async function eslint(asked) {
  const { checker, version, config } = await checkerOf(asked);
  const results = await checker.lintText(asked.text, { filePath: asked.file, warnIgnored: false }).catch((error) => {
    throw failed('failed', String(error?.message ?? error), { version, config });
  });
  const rules = checker.getRulesMetaForResults?.(results) ?? {};
  const messages = results.flatMap((result) => result.messages);
  const urls = {};
  for (const { ruleId } of messages) if (rules[ruleId]?.docs?.url) urls[ruleId] = rules[ruleId].docs.url;
  return { messages, urls, output: results[0]?.output, version, config };
}

// The rules about the format, by the plugins they have moved to since ESLint gave them up.
const OF_THE_STYLE = ['', '@stylistic/', '@stylistic/ts/', '@stylistic/js/', '@typescript-eslint/', 'style/', 'ts/'];

// What the rules say about the indent, the quotes and the semicolons, in the words of the settings of the program.
async function style(asked) {
  const { checker, version, config } = await checkerOf(asked);
  const { rules = {} } = (await checker.calculateConfigForFile(asked.file)) ?? {};
  // The first option of the rule, or what it is without one; nothing when it is off.
  const option = (name, otherwise) => {
    for (const start of OF_THE_STYLE) {
      const [severity, first] = [rules[start + name] ?? 0].flat();
      if (![0, '0', 'off'].includes(severity)) return first ?? otherwise;
    }
  };
  const [indent, quotes, semi] = [option('indent', 4), option('quotes', 'double'), option('semi', 'always')];
  const said = Object.entries({ indent, quotes, semi }).filter(([, value]) => value !== undefined);
  return {
    indent: Number.isInteger(indent) ? indent : undefined,
    tabs: indent === undefined ? undefined : indent === 'tab',
    quotes,
    semicolons: { always: 'insert', never: 'remove' }[semi],
    said: Object.fromEntries(said.map(([name, value]) => [name, String(value)])),
    version,
    config,
  };
}

// The parsers whose files are formatted in part; the others format nothing of a range.
const PARTS = /^(babel|flow|typescript|acorn|espree|meriyah|oxc|json|graphql|vue)/;

async function prettier(asked) {
  const own = packageOf('prettier', asked);
  const { found, version } = own;
  const api = await once(found, () => bring(own));
  const ignored = [...above(asked.file, asked.root)].map((at) => path.join(at, '.prettierignore')).filter((file) => is(file));
  const major = Number.parseInt(version, 10);
  // Before 3 one file is taken.
  const ignorePath = major >= 3 ? [path.join(asked.root, '.gitignore'), ...ignored] : ignored[0];
  // The configuration may have changed since the last question.
  await api.clearConfigCache();
  const config = await api.resolveConfigFile(asked.file);
  // Its plugins are named from where it is.
  process.chdir(config ? path.dirname(config) : path.dirname(path.dirname(found)));
  const options = (await api.resolveConfig(asked.file, { editorconfig: true })) ?? {};
  const { plugins } = options;
  const info = await api.getFileInfo(asked.file, { ignorePath, resolveConfig: true, ...(plugins ? { plugins } : {}) });
  if (info.ignored) return { ignored: true, version, config };
  const parser = options.parser ?? info.inferredParser;
  if (!parser) return { unknown: true, version, config };
  const whole = Boolean(asked.range) && !PARTS.test(parser);
  const [rangeStart, rangeEnd] = asked.range ?? [];
  const part = asked.range && !whole ? { rangeStart, rangeEnd } : {};
  let output;
  try {
    output = await api.format(asked.text, { ...options, ...part, filepath: asked.file });
  } catch (error) {
    // Of the file, not of Prettier: its plugins and its configuration are loaded by now.
    throw failed('syntax', String(error?.message ?? error), { version, config });
  }
  return { output, version, config, whole };
}

// The other checkers say what they found in the form of ESLint: `ruleId`, `severity` 1 or 2, `message`, the places from 1.

const STYLE = [
  ...['', '.js', '.cjs', '.mjs', '.json', '.yaml', '.yml'].map((extension) => `.stylelintrc${extension}`),
  ...['js', 'cjs', 'mjs', 'ts', 'cts', 'mts'].map((extension) => `stylelint.config.${extension}`),
];

async function stylelint(asked) {
  const own = packageOf('stylelint', asked);
  const { found, version } = own;
  const config = asked.config || configuration(asked, STYLE, (project) => project.stylelint);
  if (!config) throw failed('no-config', 'the project has no configuration of Stylelint');
  const api = await once(found, () => bring(own));
  // Where its .stylelintignore is.
  const cwd = path.dirname(path.dirname(found));
  process.chdir(cwd);
  const said = await api
    .lint({
      code: asked.text,
      codeFilename: asked.file,
      cwd,
      fix: Boolean(asked.fix),
      computeEditInfo: !asked.fix,
      quietDeprecationWarnings: true,
      ...(asked.config ? { configFile: asked.config } : {}),
    })
    .catch((error) => {
      throw failed(error?.code === 78 ? 'no-config' : 'failed', String(error?.message ?? error), { version, config });
    });
  const [result] = said.results;
  if (!result || result.ignored) return { messages: [], version, config };
  const [unknown] = result.invalidOptionWarnings ?? [];
  if (unknown) throw failed('failed', unknown.text, { version, config });
  const known = said.ruleMetadata ?? {};
  const urls = {};
  const messages = result.warnings.map((warning) => {
    const { rule } = warning;
    if (known[rule]?.url) urls[rule] = known[rule].url;
    return {
      ruleId: rule,
      severity: warning.severity === 'warning' ? 1 : 2,
      message: String(warning.text).replace(` (${rule})`, ''),
      line: warning.line,
      column: warning.column,
      endLine: warning.endLine,
      endColumn: warning.endColumn,
      fix: warning.fix,
      fixable: known[rule]?.fixable === true,
    };
  });
  // Before 16 the corrected text is the output.
  return { messages, urls, version, config, output: asked.fix ? said.code ?? said.output : undefined };
}

// Standard has no file of its own: a project that uses it names it in its package.json.
async function standard(asked) {
  const own = packageOf('standard', asked);
  const { found, version } = own;
  const isNamed = (project) => project.standard ?? project.devDependencies?.standard ?? project.dependencies?.standard;
  const config = configuration(asked, [], isNamed);
  if (!config) throw failed('no-config', 'the project does not name standard in its package.json');
  const api = await once(found, () => bring(own));
  const cwd = path.dirname(config);
  process.chdir(cwd);
  const options = { filename: asked.file, cwd, fix: Boolean(asked.fix) };
  const said =
    api.lintText.length > 2
      ? await new Promise((done, fail) => api.lintText(asked.text, options, (error, said) => (error ? fail(error) : done(said))))
      : await api.lintText(asked.text, options);
  const results = Array.isArray(said) ? said : said.results;
  return { messages: results.flatMap((result) => result.messages), output: results[0]?.output, version, config };
}

async function tslint(asked) {
  const own = packageOf('tslint', asked);
  const { found, version } = own;
  const config = configuration(asked, ['tslint.json', 'tslint.yaml', 'tslint.js']);
  if (!config) throw failed('no-config', 'the project has no tslint.json');
  const { Linter, Configuration, Replacement } = await once(found, () => bring(own));
  process.chdir(path.dirname(config));
  // `fix` of it writes to the disk.
  const linter = new Linter({ fix: false });
  linter.lint(asked.file, asked.text, Configuration.findConfiguration(config, asked.file).results);
  const { failures } = linter.getResult();
  const fixes = failures.map((failure) => failure.getFix()).filter(Boolean);
  if (asked.fix) return { messages: [], output: Replacement.applyFixes(asked.text, fixes), version, config };
  const messages = failures.map((failure) => {
    const start = failure.getStartPosition().getLineAndCharacter();
    const end = failure.getEndPosition().getLineAndCharacter();
    const parts = [failure.getFix() ?? []].flat();
    const [only] = parts;
    return {
      ruleId: failure.getRuleName(),
      severity: failure.getRuleSeverity() === 'warning' ? 1 : 2,
      message: failure.getFailure(),
      line: start.line + 1,
      column: start.character + 1,
      endLine: end.line + 1,
      endColumn: end.character + 1,
      fix: parts.length === 1 ? { range: [only.start, only.start + only.length], text: only.text } : undefined,
      fixable: parts.length > 0,
    };
  });
  return { messages, version, config };
}

async function jshint(asked) {
  const own = packageOf('jshint', asked);
  const { found, version, load } = own;
  const config = configuration(asked, ['.jshintrc'], (project) => project.jshintConfig);
  if (!config) throw failed('no-config', 'the project has no .jshintrc');
  if (asked.fix) return { messages: [], version, config };
  const { JSHINT } = await once(found, () => bring(own));
  const { dirname, globals, overrides, ...options } = load(path.join(found, 'src', 'cli.js')).getConfig(asked.file);
  JSHINT(asked.text, options, globals);
  // The last one is empty when it gave up.
  const messages = JSHINT.errors.filter(Boolean).map((error) => ({
    ruleId: error.code,
    severity: String(error.code).startsWith('E') ? 2 : 1,
    message: error.reason,
    line: error.line || 1,
    column: error.character || 1,
  }));
  return { messages, version, config };
}

const tools = { eslint, style, prettier, stylelint, standard, tslint, jshint };

async function answer(line) {
  const asked = JSON.parse(line);
  let said;
  try {
    said = await tools[asked.tool](asked);
  } catch (error) {
    said = { error: String(error?.message ?? error).slice(0, 2000), code: error?.told ?? 'failed', ...error?.more };
  }
  write(`${JSON.stringify({ id: asked.id, ...said })}\n`);
}

// One after another: they share the memory, and the last question is the one that somebody waits for.
let last = Promise.resolve();
let rest = '';
process.stdin.setEncoding('utf8');
process.stdin.on('data', (part) => {
  const lines = (rest + part).split('\n');
  rest = lines.pop();
  for (const line of lines) if (line) last = last.then(() => answer(line));
});
process.stdin.on('end', () => last.then(() => process.exit()));
// A plugin of the project that forgets a promise does not end the checks.
process.on('unhandledRejection', (error) => console.error(error));
