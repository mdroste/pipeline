import { act, renderHook } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { projectClient } from "../../lib/projectClient";
import { useProjectSelectionActions } from "./useProjectSelectionActions";
import type { ProjectReadingState } from "./useProjectReadingState";

vi.mock("../../lib/projectClient", () => ({
  projectClient: { mutate: vi.fn() },
}));
vi.mock("../../lib/workbench/researchClient", () => ({
  researchClient: { createNote: vi.fn() },
}));
vi.mock("../DialogService", () => ({ notify: vi.fn() }));

const selection = {
  revisionId: "revision",
  revisionHash: "hash",
  start: 0,
  end: 10,
  page: null,
  region: null,
  quote: "A passage",
};

it("saves the passage once when asking about it is retried", async () => {
  let annotations = 0;
  vi.mocked(projectClient.mutate).mockImplementation(async () => ({
    id: `annotation-${++annotations}`,
    workspaceId: "workspace",
    kind: "annotation",
    revision: 1,
    updatedAt: "now",
    body: {},
  }));
  const onConversation = vi
    .fn()
    .mockRejectedValueOnce(new Error("No assistant is set up"))
    .mockResolvedValue(undefined);
  const run = vi.fn(async (operation: () => Promise<unknown>) => {
    await operation().catch(() => undefined);
  });
  const { result } = renderHook(() =>
    useProjectSelectionActions({
      workspaceId: "workspace",
      data: null,
      run,
      reportError: vi.fn(),
      reading: {} as ProjectReadingState,
      setTaskId: vi.fn(),
      setTab: vi.fn(),
      onConversation,
    }),
  );
  act(() => result.current.selection(selection, "ask"));
  act(() => result.current.setSelectionBody("Is this identified?"));
  await act(() => result.current.submitSelection());
  expect(result.current.selectionAction).not.toBeNull();
  await act(() => result.current.submitSelection());
  expect(projectClient.mutate).toHaveBeenCalledTimes(1);
  expect(onConversation).toHaveBeenCalledTimes(2);
  expect(onConversation.mock.calls[1][0]).toContain("annotation-1");
  expect(result.current.selectionAction).toBeNull();
});
