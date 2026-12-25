import { readFileSync } from 'node:fs';

const lineStarts = new Map<string, number[]>();

function startsOf(file: string, text?: string): number[] {
  const cached = text === undefined ? lineStarts.get(file) : undefined;
  if (cached) return cached;
  const source = text ?? readFileSync(file, 'utf8');
  const starts = [0];
  for (let index = source.indexOf('\n'); index >= 0; index = source.indexOf('\n', index + 1)) starts.push(index + 1);
  if (text === undefined) lineStarts.set(file, starts);
  return starts;
}

export function lineAt(file: string, offset: number, text?: string): number {
  const starts = startsOf(file, text);
  const after = starts.findIndex((start) => start > offset);
  return after < 0 ? starts.length : after;
}

export function positionAt(file: string, offset: number): { line: number; character: number } {
  const line = lineAt(file, offset) - 1;
  return { line, character: offset - startsOf(file)[line]! };
}
