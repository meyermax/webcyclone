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

const FLAT = ['js', 'mjs', 'cjs', 'ts', 'mts', 'cts'].map((extension) => `eslint.config.${extension}`);
const OLD = ['', '.js', '.cjs', '.yaml', '.yml', '.json'].map((extension) => `.eslintrc${extension}`);

// Where ESLint works for a file: the nearest directory with a configuration.
function configured({ file, root }) {
  for (const at of above(file, root)) {
    const flat = FLAT.find((name) => is(at, name));
    if (flat) return { at, isFlat: true, config: path.join(at, flat) };
    const old = OLD.find((name) => is(at, name));
    if (old) return { at, isFlat: false, config: path.join(at, old) };
    const config = path.join(at, 'package.json');
    if (is(config) && read(config).eslintConfig) return { at, isFlat: false, config };
  }
}

async function eslint(asked) {
  const { found, version, major, load } = packageOf('eslint', asked);
  const own = configured(asked);
  if (!own && !asked.config) throw failed('no-config', 'the project has no configuration of ESLint');
  const directory = own?.at || asked.root;
  const config = asked.config || own.config;
  const isFlat = major >= 9 ? major >= 10 || process.env.ESLINT_USE_FLAT_CONFIG !== 'false' : own?.isFlat ?? false;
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
  const results = await checker.lintText(asked.text, { filePath: asked.file, warnIgnored: false }).catch((error) => {
    throw failed('failed', String(error?.message ?? error), { version, config });
  });
  const rules = checker.getRulesMetaForResults?.(results) ?? {};
  const messages = results.flatMap((result) => result.messages);
  const urls = {};
  for (const { ruleId } of messages) if (rules[ruleId]?.docs?.url) urls[ruleId] = rules[ruleId].docs.url;
  return { messages, urls, output: results[0]?.output, version, config };
}

// The parsers whose files are formatted in part; the others format nothing of a range.
const PARTS = /^(babel|flow|typescript|acorn|espree|meriyah|oxc|json|graphql|vue)/;

async function prettier(asked) {
  const { found, version, load } = packageOf('prettier', asked);
  const key = JSON.stringify(['prettier', found]);
  const api = await once(key, async () => {
    try {
      return load(found);
    } catch {
      const main = await import(pathToFileURL(path.join(found, 'index.mjs')).href);
      return main.default ?? main;
    }
  });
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

const tools = { eslint, prettier };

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
