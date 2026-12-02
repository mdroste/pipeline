import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { useFileBuffers } from "./useFileBuffers";
import { fileDraftKey, readFileDraft } from "../../lib/sharedFileDrafts";
import type { FileAdapter, FilePreview } from "../../lib/fileWorkspaceClient";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  localStorage.clear();
});

it("shares large file edits immediately, debounces storage, and flushes on unmount", async () => {
  vi.useFakeTimers();
  const file: FilePreview = {
    path: "main.tex",
    hash: "h",
    text: "x".repeat(1024 * 1024),
    bytes: 1024 * 1024,
    base64: null,
    mime: "text/plain",
    editable: true,
    truncated: false,
    externalPath: null,
  };
  const adapter = {
    id: "persistence-regression",
    read: vi.fn(async () => file),
  } as unknown as FileAdapter;
  const options = { adapter, onConflict: vi.fn(), setError: vi.fn() };
  const first = renderHook(() => useFileBuffers(options));
  const second = renderHook(() => useFileBuffers(options));
  await act(async () => {
    await first.result.current.load(file.path);
    await second.result.current.load(file.path);
  });
  const write = vi.spyOn(localStorage, "setItem");
  for (let i = 0; i < 10; i++) {
    act(() =>
      first.result.current.update(file.path, (old) => ({
        ...old,
        draft: `${file.text}${i}`,
      })),
    );
  }
  expect(second.result.current.buffers[file.path].draft).toBe(`${file.text}9`);
  expect(readFileDraft(adapter.id, file.path)?.draft).toBe(`${file.text}9`);
  expect(write).not.toHaveBeenCalled();
  act(() => vi.advanceTimersByTime(250));
  expect(write.mock.calls.length).toBeLessThanOrEqual(2);
  expect(
    JSON.parse(localStorage.getItem(fileDraftKey(adapter.id, file.path))!)
      .draft,
  ).toBe(`${file.text}9`);
  act(() =>
    first.result.current.update(file.path, (old) => ({
      ...old,
      draft: "Last edit before close",
    })),
  );
  first.unmount();
  expect(
    JSON.parse(localStorage.getItem(fileDraftKey(adapter.id, file.path))!)
      .draft,
  ).toBe("Last edit before close");
  second.unmount();
});

it("does not resurrect the old path when renamed before the pending write", async () => {
  vi.useFakeTimers();
  const adapter = {
    id: "pending-rename-regression",
    read: vi.fn(async () => ({
      path: "old.tex",
      hash: "h",
      text: "base",
      editable: true,
    })),
  } as unknown as FileAdapter;
  const options = { adapter, onConflict: vi.fn(), setError: vi.fn() };
  const editor = renderHook(() => useFileBuffers(options));
  await act(async () => editor.result.current.load("old.tex"));
  act(() =>
    editor.result.current.update("old.tex", (old) => ({
      ...old,
      draft: "latest",
    })),
  );
  act(() => {
    editor.result.current.remap("old.tex", "new.tex");
  });
  act(() => vi.advanceTimersByTime(300));
  expect(readFileDraft(adapter.id, "old.tex")).toBeNull();
  expect(readFileDraft(adapter.id, "new.tex")?.draft).toBe("latest");
  editor.unmount();
});
