import type { Readable, Writable } from 'node:stream';

interface Message {
  id?: number;
  method?: string;
  params?: any;
  result?: any;
  error?: { message: string };
}

export class JsonRpc {
  private readonly waiting = new Map<number, { resolve(value: any): void; reject(error: Error): void }>();
  private chunks: Buffer[] = [];
  private size = 0;
  private needed = 0;
  private nextId = 0;
  private readonly output: Writable;
  private readonly answer: (method: string, params: any) => unknown;

  constructor(input: Readable, output: Writable, answer: (method: string, params: any) => unknown = () => null) {
    this.output = output;
    this.answer = answer;
    input.on('data', (chunk: Buffer) => this.receive(chunk));
  }

  request<T = any>(method: string, params: unknown): Promise<T> {
    const id = ++this.nextId;
    this.send({ id, method, params });
    return new Promise((resolve, reject) => this.waiting.set(id, { resolve, reject }));
  }

  notify(method: string, params: unknown): void {
    this.send({ method, params });
  }

  private send(message: Message): void {
    const body = JSON.stringify({ jsonrpc: '2.0', ...message });
    this.output.write(`Content-Length: ${Buffer.byteLength(body)}\r\n\r\n${body}`);
  }

  private receive(chunk: Buffer): void {
    this.chunks.push(chunk);
    this.size += chunk.length;
    if (this.size < this.needed) return;

    let buffer = Buffer.concat(this.chunks);
    this.needed = 0;
    for (;;) {
      const headerEnd = buffer.indexOf('\r\n\r\n');
      if (headerEnd < 0) break;
      const length = Number(/Content-Length: (\d+)/i.exec(buffer.toString('ascii', 0, headerEnd))?.[1]);
      const end = headerEnd + 4 + length;
      if (buffer.length < end) {
        this.needed = end;
        break;
      }
      this.handle(JSON.parse(buffer.toString('utf8', headerEnd + 4, end)));
      buffer = buffer.subarray(end);
    }
    this.chunks = [buffer];
    this.size = buffer.length;
  }

  private handle(message: Message): void {
    if (message.method) {
      if (message.id !== undefined) this.send({ id: message.id, result: this.answer(message.method, message.params) });
      return;
    }
    const waiter = this.waiting.get(message.id!);
    this.waiting.delete(message.id!);
    if (message.error) waiter?.reject(new Error(message.error.message));
    else waiter?.resolve(message.result);
  }
}
