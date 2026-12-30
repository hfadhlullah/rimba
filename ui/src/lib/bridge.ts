// The contract with Rust. Event types are generated from crates/rimba/src/messages.rs
// (messages.ts); the commands are listed there too.

import type { Events } from './messages';

/** Some of Rimba is not in the Windows version yet, and some has another name there. */
export const WINDOWS = navigator.userAgent.includes('Windows');

type Handler = (data: any) => void;
const handlers = new Map<string, Set<Handler>>();

declare global {
  interface Window {
    rimba: { emit(name: string, data: unknown): void };
  }
}

/** Rust calls this through `window.rimba.emit(name, data)`. */
window.rimba = {
  emit(name, data) {
    handlers.get(name)?.forEach((h) => h(data));
  },
};

export function on<K extends keyof Events>(name: K, handler: (data: Events[K]) => void): () => void {
  if (!handlers.has(name)) handlers.set(name, new Set());
  handlers.get(name)!.add(handler as Handler);
  return () => handlers.get(name)?.delete(handler as Handler);
}

export function send(cmd: string, params: Record<string, string> = {}): void {
  const query = new URLSearchParams(params).toString();
  fetch(`rimba://ui/_bridge/${cmd}${query ? `?${query}` : ''}`, { method: 'POST' }).catch(() => {});
}

export function log(msg: string): void {
  send('log', { msg });
}
