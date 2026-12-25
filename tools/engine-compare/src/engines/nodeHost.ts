import path from 'node:path';
import type TypeScript from 'typescript';
import type { Edits, Location, Position, Problem } from './engine.ts';

const ts: typeof TypeScript = (await import(process.argv[2]!)).default;
const registry = ts.createDocumentRegistry(true);
let config: TypeScript.ParsedCommandLine;
let current: Project;

interface Project {
  service: TypeScript.LanguageService;
  edits: Map<string, { text: string; version: number }>;
}

function createProject(edits: Edits = {}): Project {
  const overlay = new Map(Object.entries(edits).map(([file, text]) => [file, { text, version: 1 }]));
  const readFile = (file: string) => overlay.get(file)?.text ?? ts.sys.readFile(file);
  const host: TypeScript.LanguageServiceHost = {
    getCompilationSettings: () => ({ ...config.options, ignoreDeprecations: ts.version.startsWith('6.') ? '6.0' : undefined }),
    getScriptFileNames: () => config.fileNames,
    getScriptVersion: (file) => (overlay.has(file) ? `edit-${overlay.get(file)!.version}` : 'disk'),
    getScriptSnapshot: (file) => {
      const text = readFile(file);
      return text === undefined ? undefined : ts.ScriptSnapshot.fromString(text);
    },
    getCurrentDirectory: () => path.dirname(config.options.configFilePath as string),
    getDefaultLibFileName: ts.getDefaultLibFilePath,
    fileExists: ts.sys.fileExists,
    readFile,
    readDirectory: ts.sys.readDirectory,
    directoryExists: ts.sys.directoryExists,
    getDirectories: ts.sys.getDirectories,
    realpath: ts.sys.realpath,
  };
  return { service: ts.createLanguageService(host, registry), edits: overlay };
}

function toLocation(project: Project, file: string, start: number): Location {
  const source = project.service.getProgram()!.getSourceFile(file)!;
  return { file, line: source.getLineAndCharacterOfPosition(start).line + 1 };
}

function problemsOf(project: Project): Problem[] {
  const program = project.service.getProgram()!;
  return program
    .getSourceFiles()
    .flatMap((file) => program.getSemanticDiagnostics(file))
    .filter((problem) => problem.file)
    .map((problem) => ({ ...toLocation(project, problem.file!.fileName, problem.start!), code: problem.code }));
}

const methods = {
  open(configFile: string) {
    const { config: raw } = ts.readConfigFile(configFile, ts.sys.readFile);
    config = ts.parseJsonConfigFileContent(raw, ts.sys, path.dirname(configFile), undefined, configFile);
    current = createProject();
    current.service.getProgram();
  },
  usages: ({ file, offset }: Position) =>
    (current.service.findReferences(file, offset) ?? []).flatMap((symbol) =>
      symbol.references.map((found) => toLocation(current, found.fileName, found.textSpan.start)),
    ),
  definition: ({ file, offset }: Position) =>
    (current.service.getDefinitionAtPosition(file, offset) ?? []).map((found) => toLocation(current, found.fileName, found.textSpan.start)),
  problems: () => problemsOf(current),
  problemsWith(edits: Edits) {
    const changed = createProject(edits);
    const problems = problemsOf(changed);
    changed.service.dispose();
    return problems;
  },
  editFile(file: string, text: string) {
    current.edits.set(file, { text, version: (current.edits.get(file)?.version ?? 0) + 1 });
  },
};

process.on('message', ({ id, method, params }: { id: number; method: keyof typeof methods; params: never[] }) => {
  try {
    process.send!({ id, result: (methods[method] as (...values: never[]) => unknown)(...params) });
  } catch (error) {
    process.send!({ id, error: String(error) });
  }
});
