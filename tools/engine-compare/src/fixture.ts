import { readFileSync } from 'node:fs';
import path from 'node:path';
import type { Engine, Location, Position } from './engines/engine.ts';
import { NativeEngine } from './engines/native.ts';
import { NodeEngine } from './engines/node.ts';

interface Expected {
  usages: { symbol: string; declaration: string; usages: string[]; implementations?: string[] }[];
  changes: { name: string; file: string; replace: string; with: string; breaks: string[] }[];
}

const root = path.resolve(import.meta.dirname, '../../../fixtures/nest-sample');
const expected: Expected = JSON.parse(readFileSync(path.resolve(root, process.argv[2] ?? 'expected.json'), 'utf8'));
const read = (file: string) => readFileSync(path.join(root, file), 'utf8');
const sorted = (values: string[]) => [...new Set(values)].sort();
const relative = ({ file, line }: Location) => `${path.relative(root, file)}:${line}`;

function positionOf(symbol: string, declaration: string): Position {
  const [file, line] = declaration.split(':') as [string, string];
  const lines = read(file).split('\n');
  const before = lines.slice(0, Number(line) - 1).join('\n').length + 1;
  return { file: path.join(root, file), offset: before * Number(line !== '1') + lines[Number(line) - 1]!.indexOf(symbol.split('.').at(-1)!) };
}

function namesSymbol(usage: string, symbol: string): boolean {
  const [file, line] = usage.split(':') as [string, string];
  return read(file).split('\n')[Number(line) - 1]!.includes(symbol.split('.').at(-1)!);
}

async function check(engine: Engine): Promise<{ report: string[]; failures: number }> {
  const report = [engine.name];
  let failures = 0;
  const compare = (label: string, wanted: string[], got: string[]) => {
    const missing = sorted(wanted).filter((item) => !got.includes(item));
    const extra = sorted(got).filter((item) => !wanted.includes(item));
    const passed = missing.length + extra.length === 0;
    failures += Number(!passed);
    report.push(`  ${passed ? 'ok  ' : 'FAIL'} ${label}${passed ? '' : ` missing=[${missing}] extra=[${extra}]`}`);
  };

  await engine.open(path.join(root, 'tsconfig.json'), path.join(root, 'src/main.ts'));
  for (const { symbol, declaration, usages, implementations = [] } of expected.usages) {
    const found = await engine.usages(positionOf(symbol, declaration));
    compare(`usages of ${symbol}`, [declaration, ...usages], found.map(relative));

    const calls = usages.filter((usage) => namesSymbol(usage, symbol) && !implementations.includes(usage));
    const targets = await Promise.all(calls.map((usage) => engine.definition(positionOf(symbol, usage))));
    compare(`definition of ${symbol} from ${calls.length} places`, [declaration], targets.flat().map(relative));
  }

  compare('no problems before a change', [], (await engine.problems()).map(relative));
  for (const change of expected.changes) {
    const edited = read(change.file).replace(change.replace, change.with);
    const problems = await engine.problemsWith({ [path.join(root, change.file)]: edited });
    const lines = change.breaks.map((item) => item.split(' ')[0]!);
    compare(`breaks when ${change.name}`, lines, problems.map(relative));
    const codes = problems.map((problem) => `${relative(problem)} TS${problem.code}`);
    const unexpected = codes.filter((code) => !change.breaks.includes(code));
    if (unexpected.length > 0) report.push(`  note different error code than 5.9: ${unexpected}`);
  }
  compare('no problems after the changes', [], (await engine.problems()).map(relative));
  engine.close();
  return { report, failures };
}

const engines = [new NativeEngine(root), new NodeEngine('typescript-6', '6.0.3'), new NodeEngine('typescript', '5.9.3')];
const results = await Promise.all(engines.map(check));
console.log(results.flatMap(({ report }) => report).join('\n'));

const failures = results.reduce((total, result) => total + result.failures, 0);
console.log(`${failures} failures`);
process.exit(Math.min(failures, 1));
