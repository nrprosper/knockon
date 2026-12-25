import { type ChildProcess, spawn } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { connect } from 'node:net';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { compatConfig } from './compatConfig.ts';
import type { Edits, Engine, Location, Position, Problem } from './engine.ts';
import { JsonRpc } from './jsonRpc.ts';
import { lineAt, positionAt } from './text.ts';

const packageFile = createRequire(import.meta.url).resolve('typescript-7/package.json');
const executable = createRequire(packageFile).resolve('@typescript/typescript-linux-x64/package.json');

interface Snapshot {
  snapshot: number;
  projects: { handle: number; configFileName: string }[];
}

export class NativeEngine implements Engine {
  readonly name = 'native 7.1.2';
  private readonly process: ChildProcess;
  private readonly server: JsonRpc;
  private api!: JsonRpc;
  private configFile = '';
  private versions = new Map<string, number>();
  private readonly adjustConfig: boolean;

  constructor(root: string, adjustConfig = true) {
    this.adjustConfig = adjustConfig;
    this.process = spawn(path.join(path.dirname(executable), 'lib/tsc'), ['--lsp', '--stdio'], {
      cwd: root,
      env: { HOME: process.env.HOME, PATH: '/nonexistent' },
      stdio: ['pipe', 'pipe', 'ignore'],
    });
    this.server = new JsonRpc(this.process.stdout!, this.process.stdin!, (method, params) =>
      method === 'workspace/configuration' ? params.items.map(() => null) : null,
    );
  }

  get pid(): number {
    return this.process.pid!;
  }

  async open(configFile: string, firstFile: string): Promise<void> {
    this.configFile = configFile;
    const rootUri = pathToFileURL(path.dirname(configFile)).href;
    await this.server.request('initialize', {
      processId: process.pid,
      rootUri,
      workspaceFolders: [{ uri: rootUri, name: 'project' }],
      capabilities: { textDocument: { references: {}, definition: {} } },
      initializationOptions: { userPreferences: { disableAutomaticTypeAcquisition: true } },
    });
    this.server.notify('initialized', {});
    if (this.adjustConfig) this.openDocument(configFile, compatConfig(configFile), 'json');
    this.openDocument(firstFile, readFileSync(firstFile, 'utf8'));
    const { pipe } = await this.server.request('custom/initializeAPISession', {});
    const socket = connect(pipe);
    this.api = new JsonRpc(socket, socket);
    await this.api.request('initialize', {});
  }

  async usages({ file, offset }: Position): Promise<Location[]> {
    const found = await this.server.request('textDocument/references', {
      ...this.documentPosition(file, offset),
      context: { includeDeclaration: true },
    });
    return toLocations(found);
  }

  async definition({ file, offset }: Position): Promise<Location[]> {
    return toLocations(await this.server.request('textDocument/definition', this.documentPosition(file, offset)));
  }

  async problems(): Promise<Problem[]> {
    const current = await this.currentSnapshot();
    const problems = await this.problemsIn(current);
    await this.release(current);
    return problems;
  }

  async problemsWith(edits: Edits): Promise<Problem[]> {
    const current = await this.currentSnapshot();
    const changed = await this.api.request<Snapshot>('updateSnapshot', {
      snapshot: current.snapshot,
      changes: { fileSystem: { kind: 'layer', files: edits }, fileNotifications: { changed: Object.keys(edits) }, ensurePrograms: true },
    });
    const problems = await this.problemsIn(changed, edits);
    await this.release(changed);
    await this.release(current);
    return problems;
  }

  async editFile(file: string, text: string): Promise<void> {
    if (!this.versions.has(file)) return this.openDocument(file, text);
    const version = this.versions.get(file)! + 1;
    this.versions.set(file, version);
    this.server.notify('textDocument/didChange', {
      textDocument: { uri: pathToFileURL(file).href, version },
      contentChanges: [{ text }],
    });
  }

  close(): void {
    this.process.kill();
  }

  private currentSnapshot(): Promise<Snapshot> {
    return this.api.request('getCurrentLanguageServerSnapshot', { changes: { openProjects: [this.configFile], ensurePrograms: true } });
  }

  private release({ snapshot }: Snapshot): Promise<unknown> {
    return this.api.request('release', { snapshot });
  }

  private async problemsIn({ snapshot, projects }: Snapshot, edits: Edits = {}): Promise<Problem[]> {
    const project = projects.find((candidate) => candidate.configFileName === this.configFile)!.handle;
    const found = await this.api.request<{ fileName: string; pos: number; code: number }[] | null>('getSemanticDiagnostics', { snapshot, project });
    return (found ?? []).map(({ fileName, pos, code }) => ({ file: fileName, line: lineAt(fileName, pos, edits[fileName]), code }));
  }

  private openDocument(file: string, text: string, languageId = 'typescript'): void {
    this.versions.set(file, 1);
    this.server.notify('textDocument/didOpen', { textDocument: { uri: pathToFileURL(file).href, languageId, version: 1, text } });
  }

  private documentPosition(file: string, offset: number) {
    return { textDocument: { uri: pathToFileURL(file).href }, position: positionAt(file, offset) };
  }
}

function toLocations(found: { uri: string; range: { start: { line: number } } }[] | null): Location[] {
  return (found ?? []).map(({ uri, range }) => ({ file: fileURLToPath(uri), line: range.start.line + 1 }));
}
