export interface Location {
  file: string;
  line: number;
}

export interface Problem extends Location {
  code: number;
}

export interface Position {
  file: string;
  offset: number;
}

export type Edits = Record<string, string>;

export interface Engine {
  readonly name: string;
  readonly pid: number;
  open(configFile: string, firstFile: string): Promise<void>;
  usages(position: Position): Promise<Location[]>;
  definition(position: Position): Promise<Location[]>;
  problems(): Promise<Problem[]>;
  problemsWith(edits: Edits): Promise<Problem[]>;
  editFile(file: string, text: string): Promise<void>;
  close(): void;
}
