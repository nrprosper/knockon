import { readFileSync } from 'node:fs';

const readMb = (file: string, field: string) =>
  Math.round(Number(new RegExp(`^${field}:\\s+(\\d+)`, 'm').exec(readFileSync(file, 'utf8'))![1]) / 1024);

export const settledMb = (pid: number) => readMb(`/proc/${pid}/smaps_rollup`, 'Pss');
export const residentMb = (pid: number) => readMb(`/proc/${pid}/status`, 'VmRSS');
export const peakMb = (pid: number) => readMb(`/proc/${pid}/status`, 'VmHWM');
