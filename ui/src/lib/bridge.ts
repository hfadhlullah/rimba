// The contract with Rust. See crates/rimba/src/bridge.rs for the command list.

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

export function on(name: string, handler: Handler): () => void {
  if (!handlers.has(name)) handlers.set(name, new Set());
  handlers.get(name)!.add(handler);
  return () => handlers.get(name)?.delete(handler);
}

export function send(cmd: string, params: Record<string, string> = {}): void {
  const query = new URLSearchParams(params).toString();
  fetch(`rimba://ui/_bridge/${cmd}${query ? `?${query}` : ''}`, { method: 'POST' }).catch(() => {});
}

export function log(msg: string): void {
  send('log', { msg });
}
