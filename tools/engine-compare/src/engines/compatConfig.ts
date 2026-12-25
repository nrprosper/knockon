import path from 'node:path';
import ts from 'typescript';

// TypeScript 7 rejects baseUrl and changed several defaults that 5.x projects rely on.
export function compatConfig(configFile: string): string {
  const { config } = ts.readConfigFile(configFile, ts.sys.readFile);
  const parsed = ts.parseJsonConfigFileContent(config, ts.sys, path.dirname(configFile), undefined, configFile);
  const { baseUrl, paths, strict, types, noUncheckedSideEffectImports } = parsed.options;
  const pathsRoot = baseUrl ?? (parsed.options.pathsBasePath as string | undefined) ?? path.dirname(configFile);

  const mapped = Object.entries(paths ?? {}).map(([alias, targets]) => [
    alias,
    targets.map((target) => path.resolve(pathsRoot, target)),
  ]);
  const compilerOptions = {
    ...config.compilerOptions,
    baseUrl: null,
    paths: { ...(baseUrl ? { '*': [`${baseUrl}/*`] } : {}), ...Object.fromEntries(mapped) },
    strict: strict ?? false,
    types: types ?? ['*'],
    noUncheckedSideEffectImports: noUncheckedSideEffectImports ?? false,
  };
  return JSON.stringify({ ...config, compilerOptions });
}
