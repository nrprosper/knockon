import { readFileSync } from 'node:fs';
import path from 'node:path';
import ts from 'typescript';
import type { Position } from './engines/engine.ts';

export interface PickedSymbol extends Position {
  name: string;
  mentions: number;
}

export function projectFiles(configFile: string): string[] {
  const { config } = ts.readConfigFile(configFile, ts.sys.readFile);
  return ts.parseJsonConfigFileContent(config, ts.sys, path.dirname(configFile)).fileNames;
}

export function pickSymbols(files: string[], perGroup: number): Record<string, PickedSymbol[]> {
  const texts = files.map((file) => ({ file, text: readFileSync(file, 'utf8') }));
  const mentions = new Map<string, number>();
  const declared = new Map<string, PickedSymbol[]>();
  for (const { file, text } of texts) {
    for (const [word] of text.matchAll(/[A-Za-z_$][\w$]{4,}/g)) mentions.set(word, (mentions.get(word) ?? 0) + 1);
    for (const match of text.matchAll(/^export (?:abstract )?(?:class|function|const|interface|enum) ([\w$]+)/gm)) {
      const name = match[1]!;
      const offset = match.index + match[0].length - name.length;
      declared.set(name, [...(declared.get(name) ?? []), { name, file, offset, mentions: 0 }]);
    }
  }
  const unique = [...declared.values()]
    .filter((places) => places.length === 1)
    .map(([place]) => ({ ...place!, mentions: mentions.get(place!.name) ?? 0 }))
    .sort((a, b) => a.mentions - b.mentions);
  const between = (low: number, high: number) => {
    const group = unique.filter((symbol) => symbol.mentions >= low && symbol.mentions <= high);
    return Array.from({ length: Math.min(perGroup, group.length) }, (_, index) => group[Math.floor((index * group.length) / perGroup)]!);
  };
  return { rare: between(3, 6), common: between(30, 100), 'very common': unique.slice(-perGroup) };
}
