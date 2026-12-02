import { act, cleanup, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { useManuscriptDocument } from "./useManuscriptDocument";
import {
  fileDraftKey,
  projectFileScope,
  readFileDraft,
} from "../../lib/sharedFileDrafts";
const mocks = vi.hoisted(() => ({ editor: vi.fn() }));
vi.mock("../../lib/studioClient", () => ({ studioClient: mocks }));
vi.mock("../DialogService", () => ({ confirmDialog: vi.fn() }));
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.restoreAllMocks();
  localStorage.clear();
});

it("debounces manuscript typing while keeping the shared draft current and flushes before close", async () => {
  vi.useFakeTimers();
  const workspaceId = "manuscript-persistence-regression";
  const file = {
    path: "main.tex",
    hash: "h",
    content: "x".repeat(1024 * 1024),
    checkpointId: null,
  };
  mocks.editor.mockResolvedValue(file);
  const editor = renderHook(() =>
    useManuscriptDocument({
      workspaceId,
      documentId: undefined,
      active: true,
      reopened: 0,
      onRefresh: vi.fn(),
      onOpen: vi.fn(),
      onCompare: vi.fn(),
      setError: vi.fn(),
      run: vi.fn(),
    }),
  );
  await act(async () => editor.result.current.openFile(file.path, ""));
  const write = vi.spyOn(localStorage, "setItem");
  const key = fileDraftKey(projectFileScope(workspaceId), file.path);
  for (let i = 0; i < 10; i++)
    act(() => editor.result.current.editDraft(`${file.content}${i}`));
  expect(readFileDraft(projectFileScope(workspaceId), file.path)?.draft).toBe(
    `${file.content}9`,
  );
  expect(write).not.toHaveBeenCalled();
  act(() => vi.advanceTimersByTime(300));
  expect(write.mock.calls.filter(([name]) => name === key)).toHaveLength(1);
  act(() => editor.result.current.editDraft("Last edit"));
  editor.unmount();
  expect(JSON.parse(localStorage.getItem(key)!).draft).toBe("Last edit");
});
