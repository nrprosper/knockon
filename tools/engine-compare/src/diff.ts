import { readFileSync } from 'node:fs';

interface Report {
  result: { engine: string };
  answers: Record<string, string[]>;
  problems: string[];
}

const [first, second] = process.argv.slice(2, 4).map((file): Report => JSON.parse(readFileSync(file, 'utf8')));
const notIn = (from: string[], other: string[]) => {
  const known = new Set(other);
  return from.filter((item) => !known.has(item));
};
const lines = (report: Report) => [...new Set(report.problems.map((problem) => problem.split(' ')[0]!))];

const symbols = Object.keys(first!.answers);
let matching = 0;
for (const symbol of symbols) {
  const [a, b] = [first!.answers[symbol]!, second!.answers[symbol] ?? []];
  const [onlyFirst, onlySecond] = [notIn(a, b).length, notIn(b, a).length];
  if (onlyFirst + onlySecond === 0) matching++;
  else console.log(`  differs: only ${first!.result.engine} ${onlyFirst}, only ${second!.result.engine} ${onlySecond}`);
}
console.log(`usages: ${matching} of ${symbols.length} symbols match`);
console.log(`problems: ${first!.problems.length} and ${second!.problems.length}`);
console.log(`  lines only in ${first!.result.engine}: ${notIn(lines(first!), lines(second!)).length}`);
console.log(`  lines only in ${second!.result.engine}: ${notIn(lines(second!), lines(first!)).length}`);
