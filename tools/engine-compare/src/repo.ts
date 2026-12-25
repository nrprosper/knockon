import { mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { parseArgs } from 'node:util';
import type { Engine } from './engines/engine.ts';
import { NativeEngine } from './engines/native.ts';
import { NodeEngine } from './engines/node.ts';
import { peakMb, residentMb, settledMb } from './memory.ts';
import { pickSymbols, projectFiles } from './pickSymbols.ts';

const { values: options } = parseArgs({
  options: { config: { type: 'string' }, engine: { type: 'string' }, out: { type: 'string' }, rounds: { type: 'string', default: '15' } },
});
const configFile = path.resolve(options.config!);
const root = path.dirname(configFile);
const create: Record<string, () => Engine> = {
  native: () => new NativeEngine(root),
  'node-6': () => new NodeEngine('typescript-6', '6.0.3'),
  'node-5': () => new NodeEngine('typescript', '5.9.3'),
};

const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const percentile = (values: number[], share: number) => [...values].sort((a, b) => a - b)[Math.ceil(values.length * share) - 1]!;
async function timed<T>(action: () => Promise<T>): Promise<[number, T]> {
  const start = performance.now();
  const result = await action();
  return [Math.round((performance.now() - start) * 10) / 10, result];
}

const files = projectFiles(configFile);
const groups = pickSymbols(files, 5);
const [first] = groups.rare!;

const [firstAnswerMs, engine] = await timed(async () => {
  const started = create[options.engine!]!();
  await started.open(configFile, first!.file);
  await started.usages(first!);
  return started;
});
const [allProblemsMs, problems] = await timed(() => engine.problems());
await pause(2000);
const settled = settledMb(engine.pid);

const usages: Record<string, unknown> = {};
const answers: Record<string, string[]> = {};
for (const [group, symbols] of Object.entries(groups)) {
  const times: number[] = [];
  let most = 0;
  for (const symbol of symbols) {
    const found = await engine.usages(symbol);
    most = Math.max(most, found.length);
    answers[symbol.name] = [...new Set(found.map(({ file, line }) => `${path.relative(root, file)}:${line}`))].sort();
  }
  for (let round = 0; round < Number(options.rounds); round++) {
    for (const symbol of symbols) times.push((await timed(() => engine.usages(symbol)))[0]);
  }
  usages[group] = { p50: percentile(times, 0.5), p95: percentile(times, 0.95), worst: Math.max(...times), mostUsages: most };
}

const edited = groups.common![0]!;
const text = readFileSync(edited.file, 'utf8');
const [afterEditMs] = await timed(async () => {
  await engine.editFile(edited.file, `${text}\nexport const knockonProbe = 1;\n`);
  await engine.usages(edited);
});

const before = residentMb(engine.pid);
let held = before;
const sampler = setInterval(() => (held = Math.max(held, residentMb(engine.pid))), 50);
const edits = Object.fromEntries(groups.common!.map(({ file }) => [file, `${readFileSync(file, 'utf8')}\nexport const knockonProbe: number = 'text';\n`]));
const [secondVersionMs, changed] = await timed(() => engine.problemsWith(edits));
clearInterval(sampler);

const result = {
  engine: engine.name,
  files: files.length,
  firstAnswerMs,
  allProblemsMs,
  problems: problems.length,
  usages,
  afterEditMs,
  secondVersion: { ms: secondVersionMs, extraMb: held - before, foundAllEdits: Object.keys(edits).every((file) => changed.some((problem) => problem.file === file)) },
  memoryMb: { settled, peak: peakMb(engine.pid) },
};
engine.close();
console.log(JSON.stringify(result, null, 2));
if (options.out) {
  mkdirSync(path.dirname(options.out), { recursive: true });
  const lines = problems.map(({ file, line, code }) => `${path.relative(root, file)}:${line} TS${code}`).sort();
  writeFileSync(options.out, JSON.stringify({ result, answers, problems: lines }));
}
process.exit(0);
