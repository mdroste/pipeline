import { it, expect, vi } from "vitest";
import { pollFiles } from "./filePolling";
import type { FileAdapter } from "../../lib/fileWorkspaceClient";

it("batches the tree and buffers for the same adapter and stops on detach", async () => {
  vi.useFakeTimers();
  try {
    const stat = vi.fn(async (paths: string[]) =>
      paths.map((path) => ({ path })),
    );
    const adapter = { stat } as unknown as FileAdapter;
    const first = pollFiles(adapter, async (read) => {
      expect((await read(["", "dir"])).map((x) => x.path)).toEqual(["", "dir"]);
    });
    const second = pollFiles(adapter, async (read) => {
      expect((await read(["dir", "a"])).map((x) => x.path)).toEqual([
        "dir",
        "a",
      ]);
    });
    await vi.advanceTimersByTimeAsync(2000);
    expect(stat).toHaveBeenCalledExactlyOnceWith(["", "dir", "a"]);
    first();
    second();
    await vi.advanceTimersByTimeAsync(2000);
    expect(stat).toHaveBeenCalledTimes(1);
  } finally {
    vi.useRealTimers();
  }
});
