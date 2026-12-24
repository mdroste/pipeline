import "@testing-library/jest-dom/vitest";

// Node 25 exposes an experimental process-level localStorage that can shadow
// jsdom's implementation in Vitest workers. Tests need deterministic,
// browser-shaped storage regardless of the developer's Node runtime.
class MemoryStorage implements Storage {
  private values = new Map<string, string>();

  get length() {
    return this.values.size;
  }
  clear() {
    this.values.clear();
  }
  getItem(key: string) {
    return this.values.get(key) ?? null;
  }
  key(index: number) {
    return [...this.values.keys()][index] ?? null;
  }
  removeItem(key: string) {
    this.values.delete(key);
  }
  setItem(key: string, value: string) {
    this.values.set(String(key), String(value));
  }
}

Object.defineProperty(globalThis, "localStorage", {
  configurable: true,
  value: new MemoryStorage(),
});
import { afterEach } from "vitest";
import { cleanup, configure } from "@testing-library/react";

// The first test in a file also loads its lazy views, which can take longer than
// the default second on a busy machine. Passing tests do not wait any longer.
configure({ asyncUtilTimeout: 4000 });

afterEach(() => {
  cleanup();
  // The router reflects routes into the window hash; a leftover hash must not
  // leak a location into the next test's app mount.
  window.history.replaceState(null, "", "#");
});
