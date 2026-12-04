import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { useFileBuffers } from "./useFileBuffers";
import type { FileAdapter, FilePreview } from "../../lib/fileWorkspaceClient";

afterEach(() => {
  cleanup();
  localStorage.clear();
});

const preview = (path: string, text: string): FilePreview => ({
  path,
  hash: `${path}:${text}`,
  text,
  bytes: text.length,
  base64: null,
  mime: "text/plain",
  editable: true,
  truncated: false,
  externalPath: null,
});

it("keeps a reload and a removal made in the same task as another file's update", async () => {
  const disk: Record<string, string> = {
    "results.csv": "a,b\n1,2",
    "tmp.log": "started",
    "notes.md": "Notes",
  };
  const adapter = {
    id: "buffer-updates",
    read: vi.fn(async (path: string) => preview(path, disk[path])),
  } as unknown as FileAdapter;
  const options = { adapter, onConflict: vi.fn(), setError: vi.fn() };
  const { result } = renderHook(() => useFileBuffers(options));
  await act(async () => {
    for (const path of Object.keys(disk)) await result.current.load(path);
  });
  disk["results.csv"] = "a,b\n3,4";
  await act(async () => {
    // A background reload, then the deleted file's buffer goes, then another
    // file changes, all before React renders.
    await result.current.load("results.csv", true);
    result.current.forget("tmp.log");
    result.current.update("notes.md", (old) => ({
      ...old,
      status: "The file changed on disk.",
    }));
  });
  const { buffers } = result.current;
  expect(buffers["results.csv"].file.text).toBe("a,b\n3,4");
  expect(buffers["results.csv"].draft).toBe("a,b\n3,4");
  expect(buffers["tmp.log"]).toBeUndefined();
  expect(buffers["notes.md"].status).toBe("The file changed on disk.");
  expect(result.current.latest.current).toBe(buffers);
});
