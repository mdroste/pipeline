import { expect, it, vi } from "vitest";
import { runtimeClient } from "./runtimeClient";
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
it("combines simultaneous reads and follows a stale answer with one fresh read", async () => {
  let resolve!: (value: unknown) => void;
  invoke
    .mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    )
    .mockResolvedValueOnce([{ sessionId: "new" }]);
  const first = runtimeClient.activeTurns();
  expect(runtimeClient.activeTurns()).toBe(first);
  await Promise.resolve();
  const second = runtimeClient.activeTurns();
  expect(runtimeClient.activeTurns()).toBe(second);
  expect(invoke).toHaveBeenCalledTimes(1);
  resolve([]);
  expect(await first).toEqual([]);
  expect(await second).toEqual([{ sessionId: "new" }]);
  expect(invoke).toHaveBeenCalledTimes(2);
});
