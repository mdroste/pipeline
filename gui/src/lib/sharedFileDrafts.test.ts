import { afterEach, expect, it, vi } from "vitest";
import {
  fileDraftKey,
  listFileDraftPaths,
  moveFileDrafts,
  readFileDraft,
  removeFileDraft,
  writeFileDraft,
  publishFileDraft,
  subscribeFileDrafts,
} from "./sharedFileDrafts";

afterEach(() => {
  vi.restoreAllMocks();
  localStorage.clear();
});

it("shares edits without serialization or storage and persists only on flush", () => {
  const scope = "debounced-draft-test";
  const listener = vi.fn();
  const unsubscribe = subscribeFileDrafts(scope, listener);
  const storage = vi.spyOn(localStorage, "setItem");
  const serialize = vi.spyOn(JSON, "stringify");
  const file = { path: "main.tex", hash: "h", text: "x".repeat(1024 * 1024) };
  let value = { file, draft: file.text };
  for (let i = 0; i < 10; i++) {
    value = { file, draft: `${file.text}${i}` };
    publishFileDraft(scope, value);
  }
  expect(listener).toHaveBeenCalledTimes(10);
  expect(readFileDraft(scope, file.path)).toBe(value);
  expect(serialize).not.toHaveBeenCalled();
  expect(storage).not.toHaveBeenCalled();
  writeFileDraft(scope, value);
  expect(storage).toHaveBeenCalledOnce();
  expect(serialize).toHaveBeenCalledOnce();
  expect(listener).toHaveBeenCalledTimes(10);
  unsubscribe();
  removeFileDraft(scope, file.path);
});

it("moves a pending edit and lets a clean publication supersede a stored draft", () => {
  const scope = "pending-move-test";
  const file = { path: "old/main.tex", hash: "h", text: "base" };
  writeFileDraft(scope, { file, draft: "older" });
  publishFileDraft(scope, { file, draft: "latest" });
  moveFileDrafts(scope, "old", "new");
  expect(readFileDraft(scope, "new/main.tex")?.draft).toBe("latest");
  expect(readFileDraft(scope, file.path)).toBeNull();
  publishFileDraft(scope, {
    file: { ...file, path: "new/main.tex" },
    draft: "base",
  });
  expect(readFileDraft(scope, "new/main.tex")).toBeNull();
  expect(listFileDraftPaths(scope)).toEqual([]);
  removeFileDraft(scope, "new/main.tex");
});

it("keeps corrupt drafts visible to warnings without blocking a valid draft move", () => {
  const scope = "corrupt-draft-test";
  localStorage.setItem(fileDraftKey(scope, "old/bad.tex"), "{");
  writeFileDraft(scope, {
    file: { path: "old/good.tex", hash: "h", text: "base" },
    draft: "unsaved",
  });
  expect(listFileDraftPaths(scope)).toEqual(["old/bad.tex", "old/good.tex"]);
  moveFileDrafts(scope, "old", "new");
  expect(readFileDraft(scope, "new/good.tex")?.draft).toBe("unsaved");
  expect(localStorage.getItem(fileDraftKey(scope, "old/bad.tex"))).toBe("{");
  expect(localStorage.getItem(fileDraftKey(scope, "old/good.tex"))).toBeNull();
});

it("reads a corrupt draft envelope as no draft instead of throwing", () => {
  const scope = "corrupt-read-test";
  localStorage.setItem(fileDraftKey(scope, "main.tex"), "{not json");
  expect(readFileDraft(scope, "main.tex")).toBeNull();
  // The entry still counts as a retained draft until the file is opened.
  expect(listFileDraftPaths(scope)).toEqual(["main.tex"]);
  writeFileDraft(scope, {
    file: { path: "main.tex", hash: "h", text: "saved" },
    draft: "saved",
  });
  expect(localStorage.getItem(fileDraftKey(scope, "main.tex"))).toBeNull();
  expect(listFileDraftPaths(scope)).toEqual([]);
});

it("lists and moves a draft retained only in memory after a storage failure", () => {
  const scope = "memory-draft-test";
  const value = {
    file: { path: "old/main.tex", hash: "original", text: "base" },
    draft: "unsaved",
  };
  const fail = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
    throw new Error("full");
  });
  expect(() => writeFileDraft(scope, value)).toThrow("full");
  expect(listFileDraftPaths(scope)).toEqual(["old/main.tex"]);
  expect(readFileDraft(scope, "old/main.tex")).toEqual(value);
  fail.mockRestore();
  moveFileDrafts(scope, "old", "new");
  expect(listFileDraftPaths(scope)).toEqual(["new/main.tex"]);
  expect(readFileDraft(scope, "new/main.tex")?.draft).toBe("unsaved");
  removeFileDraft(scope, "new/main.tex");
});

it("does not move a draft from a scope whose name extends this scope", () => {
  writeFileDraft("prefix.extra", {
    file: { path: "a.tex", hash: "h", text: "a" },
    draft: "b",
  });
  moveFileDrafts("prefix", "extra.a.tex", "wrong.tex");
  expect(readFileDraft("prefix.extra", "a.tex")?.draft).toBe("b");
  expect(listFileDraftPaths("prefix")).toEqual([]);
});
