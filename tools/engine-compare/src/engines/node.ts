import { type ChildProcess, fork } from 'node:child_process';
import type { Edits, Engine, Location, Position, Problem } from './engine.ts';

export class NodeEngine implements Engine {
  readonly name: string;
  private readonly process: ChildProcess;
  private readonly waiting = new Map<number, { resolve(value: any): void; reject(error: Error): void }>();
  private nextId = 0;

  constructor(packageName: 'typescript' | 'typescript-6', version: string) {
    this.name = `node ${version}`;
    this.process = fork(new URL('./nodeHost.ts', import.meta.url), [packageName], { execArgv: ['--max-old-space-size=12288'] });
    this.process.on('message', ({ id, result, error }: { id: number; result: unknown; error?: string }) => {
      const waiter = this.waiting.get(id);
      this.waiting.delete(id);
      if (error) waiter?.reject(new Error(error));
      else waiter?.resolve(result);
    });
  }

  get pid(): number {
    return this.process.pid!;
  }

  open(configFile: string, firstFile: string): Promise<void> {
    return this.call('open', configFile, firstFile);
  }

  usages(position: Position): Promise<Location[]> {
    return this.call('usages', position);
  }

  definition(position: Position): Promise<Location[]> {
    return this.call('definition', position);
  }

  problems(): Promise<Problem[]> {
    return this.call('problems');
  }

  problemsWith(edits: Edits): Promise<Problem[]> {
    return this.call('problemsWith', edits);
  }

  editFile(file: string, text: string): Promise<void> {
    return this.call('editFile', file, text);
  }

  close(): void {
    this.process.kill();
  }

  private call<T>(method: string, ...params: unknown[]): Promise<T> {
    const id = ++this.nextId;
    this.process.send({ id, method, params });
    return new Promise((resolve, reject) => this.waiting.set(id, { resolve, reject }));
  }
}
