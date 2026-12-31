import { afterEach, expect, it, vi } from "vitest";
import {
  checkDraftDestination,
  fileDraftKey,
  listFileDraftPaths,
  moveFileDrafts,
  readFileDraft,
  removeFileDraft,
  retainFileDrafts,
  writeFileDraft,
  publishFileDraft,
  subscribeFileDrafts,
  subscribeFileMoves,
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

it("retains an edit that supersedes a retry of an older write", () => {
  const scope = "retry-draft";
  const file = { path: "a.md", hash: "h", text: "base" };
  publishFileDraft(scope, { file, draft: "first" });
  vi.spyOn(localStorage, "setItem").mockImplementationOnce(() => {
    publishFileDraft(scope, { file, draft: "second" });
  });
  expect(retainFileDrafts()).toContain(file.path);
  expect(readFileDraft(scope, file.path)?.draft).toBe("second");
  expect(retainFileDrafts()).not.toContain(file.path);
  expect(readFileDraft(scope, file.path)?.draft).toBe("second");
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

it.each([true, false])(
  "refuses a folder move over a different draft (pending %s)",
  (pending) => {
    const scope = "collision-" + pending;
    const draft = (path: string) => ({
      file: { path, text: "", hash: "h" },
      draft: path,
    });
    writeFileDraft(scope, draft("old/main.tex"));
    (pending ? publishFileDraft : writeFileDraft)(scope, draft("new/main.tex"));
    expect(() => moveFileDrafts(scope, "old", "new")).toThrow(
      /own unsaved draft/,
    );
    for (const path of ["old/main.tex", "new/main.tex"]) {
      expect(readFileDraft(scope, path)?.draft).toEqual(path);
      removeFileDraft(scope, path);
    }
  },
);

it("keeps both drafts when the destination changes while a move is in flight", () => {
  const scope = "late-collision";
  const edit = (path: string) => ({
    file: { path, hash: "h", text: "" },
    draft: path + " unsaved",
  });
  writeFileDraft(scope, edit("before"));
  checkDraftDestination(scope, "after");
  writeFileDraft(scope, edit("after"));
  expect(() => moveFileDrafts(scope, "before", "after")).toThrow(
    /own unsaved draft/,
  );
  for (const path of ["before", "after"]) {
    const stored = JSON.parse(localStorage.getItem(fileDraftKey(scope, path))!);
    expect(stored).toMatchObject(edit(path));
    removeFileDraft(scope, path);
  }
});

it("rolls back a partially stored folder move when storage fills up", () => {
  const scope = "full-during-move";
  for (const path of ["old/a", "old/b"])
    writeFileDraft(scope, { file: { path, hash: "h", text: "" }, draft: path });
  const write = localStorage.setItem.bind(localStorage);
  vi.spyOn(localStorage, "setItem")
    .mockImplementationOnce(write)
    .mockImplementationOnce(() => {
      throw Error("Full");
    });
  expect(() => moveFileDrafts(scope, "old", "new")).toThrow("Full");
  expect(listFileDraftPaths(scope).sort()).toEqual(["old/a", "old/b"]);
  for (const path of ["old/a", "old/b"]) {
    expect(readFileDraft(scope, path)?.draft).toBe(path);
    removeFileDraft(scope, path);
  }
});

it("tells other editors of a move once its drafts have moved, and never of a refused one", () => {
  const scope = "move-notice";
  const edit = (path: string) => ({
    file: { path, hash: "h", text: "" },
    draft: path + " unsaved",
  });
  writeFileDraft(scope, edit("old/main.tex"));
  const seen: unknown[] = [];
  const stop = subscribeFileMoves(scope, (from, to) =>
    seen.push([from, to, listFileDraftPaths(scope)]),
  );
  moveFileDrafts(scope, "old", "new");
  // A file with no draft still moved.
  moveFileDrafts(scope, "clean.tex", "renamed.tex");
  const moves = [
    ["old", "new", ["new/main.tex"]],
    ["clean.tex", "renamed.tex", ["new/main.tex"]],
  ];
  expect(seen).toEqual(moves);
  writeFileDraft(scope, edit("other.tex"));
  expect(() => moveFileDrafts(scope, "other.tex", "new/main.tex")).toThrow(
    /own unsaved draft/,
  );
  stop();
  moveFileDrafts(scope, "new", "last");
  expect(seen).toEqual(moves);
});
