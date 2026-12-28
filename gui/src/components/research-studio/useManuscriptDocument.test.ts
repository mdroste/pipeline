import { act, renderHook } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import {
  projectFileScope,
  readFileDraft,
  subscribeFileDrafts,
  writeFileDraft,
} from "../../lib/sharedFileDrafts";
import { useManuscriptDocument } from "./useManuscriptDocument";

const editor = vi.hoisted(() => vi.fn());
vi.mock("../../lib/studioClient", () => ({ studioClient: { editor } }));

const path = "main.tex";
const workspaceId = "open-test";
const scope = projectFileScope(workspaceId);
const original = { path, hash: "h1", content: "Original", checkpointId: null };
const openEditor = () =>
  renderHook(() =>
    useManuscriptDocument({
      workspaceId,
      active: true,
      reopened: 0,
      run: vi.fn(),
      setError: vi.fn(),
      onRefresh: vi.fn(),
      onOpen: vi.fn(),
      onCompare: vi.fn(),
    }),
  );
function delayRead() {
  let finish!: () => void;
  editor.mockImplementationOnce(
    () =>
      new Promise((resolve) => {
        finish = () => resolve(original);
      }),
  );
  return () => finish();
}
afterEach(() => {
  localStorage.clear();
  editor.mockReset();
});

it("drops a late read of the working file after a request for another copy", async () => {
  const finish = delayRead();
  const { result } = openEditor();
  const earlier = result.current.openFile(path, "");
  const copy = {
    ...original,
    hash: "h2",
    content: "Task",
    checkpointId: "copy",
  };
  editor.mockResolvedValueOnce(copy);
  await act(() => result.current.openFile(path, "copy"));
  writeFileDraft(scope, {
    file: { path, hash: "h1", text: "Original" },
    draft: "Working edit",
  });
  await act(async () => {
    finish();
    await earlier;
  });
  expect(result.current.file).toEqual(copy);
  expect(result.current.draft).toBe("Task");
  expect(readFileDraft(scope, path)?.draft).toBe("Working edit");
});

it("keeps a newer save as the base while a different legacy draft stays recoverable", async () => {
  const key = "pipeline.manuscriptDraft.open-test.working.main.tex";
  localStorage.setItem(
    key,
    JSON.stringify({ file: original, draft: "Earlier draft" }),
  );
  const finish = delayRead();
  const { result } = openEditor();
  const pending = result.current.openFile(path, "");
  const saved = {
    file: { path, hash: "h3", text: "Saved elsewhere" },
    draft: "Saved elsewhere",
  };
  writeFileDraft(scope, saved);
  await act(async () => {
    finish();
    await pending;
  });
  expect(result.current.file?.hash).toBe("h3");
  expect(result.current.draft).toBe(saved.draft);
  expect(result.current.dirty).toBe(false);
  expect(result.current.recoveredDraft).toBe("Earlier draft");
  expect(localStorage.getItem(key)).not.toBeNull();
  expect(readFileDraft(scope, path)).toBeNull();
});

it("never publishes the result of a read after closing the editor", async () => {
  const finish = delayRead();
  const { result, unmount } = openEditor();
  const pending = result.current.openFile(path, "");
  unmount();
  const published = vi.fn();
  const stop = subscribeFileDrafts(scope, published);
  try {
    finish();
    await pending;
    expect(published).not.toHaveBeenCalled();
  } finally {
    stop();
  }
});

it("switches draft subscriptions before the new copy renders", async () => {
  const { result } = openEditor();
  const copy = {
    path,
    hash: "copy-base",
    content: "Task",
    checkpointId: "copy",
  };
  const taskScope = projectFileScope(workspaceId, "copy");
  editor.mockResolvedValueOnce(original).mockResolvedValueOnce(copy);
  await act(() => result.current.openFile(path, ""));
  await act(async () => {
    await result.current.openFile(path, "copy");
    // Both editors publish before React commits the checkpoint change.
    writeFileDraft(taskScope, {
      file: { path, hash: copy.hash, text: copy.content },
      draft: "Task edit",
    });
    writeFileDraft(scope, {
      file: { path, hash: original.hash, text: original.content },
      draft: "Separate working edit",
    });
    result.current.stashDraft();
  });
  expect(result.current.file).toEqual(copy);
  expect(result.current.draft).toBe("Task edit");
  expect(readFileDraft(taskScope, path)?.draft).toBe("Task edit");
  expect(readFileDraft(scope, path)?.draft).toBe("Separate working edit");
});
