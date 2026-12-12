import { act, renderHook, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { studioClient } from "../../lib/studioClient";
import { useManuscriptReferences } from "./useManuscriptReferences";

it("opens the selected manuscript inside its edit copy and isolates history by working copy", async () => {
  const read = vi.spyOn(studioClient, "editor").mockResolvedValue({
    path: "paper.tex",
    hash: "hash",
    content: "text",
    checkpointId: "edit",
  });
  const stashDraft = vi.fn();
  const openFile = vi.fn(async () => {});
  const reveal = vi.fn();
  const options = {
    workspaceId: "project",
    documentId: "paper",
    checkpoint: "edit",
    selected: "paper.tex",
    path: "proofs.tex",
    paths: ["main.tex", "paper.tex", "proofs.tex"],
    dirty: true,
    run: async (work: () => Promise<unknown>) => {
      await work();
    },
    stashDraft,
    openFile,
    reveal,
  };
  const { result, rerender } = renderHook(
    (values: typeof options) => useManuscriptReferences(values),
    { initialProps: options },
  );
  expect(result.current!.root).toBe("paper.tex");
  expect(result.current!.scope).toBe("workspace:project:edit");
  await result.current!.read("paper.tex");
  expect(read).toHaveBeenCalledWith("project", "paper.tex", "edit");
  const origin = {
    path: "proofs.tex",
    line: 5,
    start: 32,
    end: 38,
    scroll: { top: 240, left: 12 },
  };
  const target = { path: "paper.tex", line: 7, start: 51, end: 56 };
  act(() => result.current!.jump(target, origin));
  await waitFor(() =>
    expect(reveal).toHaveBeenCalledWith({ ...target, focusEditor: true }),
  );
  expect(stashDraft).toHaveBeenCalledBefore(openFile);
  expect(openFile).toHaveBeenCalledWith("paper.tex", "edit");
  rerender({ ...options, path: "paper.tex", checkpoint: "" });
  expect(result.current!.back).toBeUndefined();
  rerender({ ...options, path: "paper.tex" });
  act(() => result.current!.back!());
  await waitFor(() =>
    expect(reveal).toHaveBeenCalledWith({ ...origin, focusEditor: true }),
  );
  expect(openFile).toHaveBeenLastCalledWith("proofs.tex", "edit");
  expect(result.current!.back).toBeUndefined();
  read.mockRestore();
});
