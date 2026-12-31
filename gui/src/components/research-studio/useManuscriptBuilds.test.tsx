import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { useManuscriptBuilds } from "./useManuscriptBuilds";
import type { ProjectHome } from "../../lib/projectClient";

const mocks = vi.hoisted(() => ({
  records: vi.fn(),
  mutate: vi.fn(),
  listExecutionProfiles: vi.fn(),
}));
vi.mock("../../lib/studioClient", async (original) => ({
  ...(await original<typeof import("../../lib/studioClient")>()),
  studioClient: mocks,
}));
vi.mock("../../lib/workbench/executionClient", () => ({
  executionClient: mocks,
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const configuration = (id: string) => ({
  id,
  revision: 1,
  body: {
    recordType: "configuration",
    config: { documentId: null },
    profile: { id: `profile_${id}`, revision: 1 },
  },
});
type Props = {
  executions: unknown[];
  active?: boolean;
  reopened?: number;
};
function setup(initial: Props) {
  const setError = vi.fn();
  return renderHook(
    ({ executions, active = true, reopened = 0 }: Props) =>
      useManuscriptBuilds({
        workspaceId: "ws",
        documentId: null,
        data: { executions } as unknown as ProjectHome,
        onRefresh: vi.fn(async () => undefined),
        setError,
        reopened,
        active,
      }),
    { initialProps: initial },
  );
}
beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  mocks.listExecutionProfiles.mockResolvedValue([]);
  mocks.mutate.mockResolvedValue({});
});

it("lets go of a chosen configuration that is no longer saved, but not one chosen during a load", async () => {
  mocks.records.mockResolvedValue([configuration("c1")]);
  const { result } = setup({ executions: [] });
  await waitFor(() => expect(result.current.buildsLoaded).toBe(true));
  act(() => result.current.setConfigId("c1"));
  expect(result.current.chosen?.id).toBe("c1");
  mocks.records.mockResolvedValue([]);
  await act(() => result.current.refresh());
  expect(result.current.configId).toBe("");

  let finish!: (value: unknown[]) => void;
  mocks.records.mockReturnValue(new Promise((done) => (finish = done)));
  let loading!: Promise<void>;
  act(() => {
    loading = result.current.refresh();
  });
  act(() => result.current.setConfigId("c2"));
  await act(async () => {
    finish([configuration("c1")]);
    await loading;
  });
  expect(result.current.configId).toBe("c2");
});

it("reads build records again only for a LaTeX run, and not while hidden", async () => {
  // Receipts for both runs, so neither starts an inspection of its own.
  const receipt = (id: string) => ({
    id: `build_${id}`,
    revision: 1,
    body: { recordType: "receipt", documentId: null, executionId: id },
  });
  mocks.records.mockResolvedValue([
    configuration("c1"),
    receipt("a"),
    receipt("b"),
  ]);
  const run = (id: string, outcome: string, adapter = "latex") => ({
    id,
    outcome,
    adapter,
  });
  const { rerender } = setup({ executions: [run("a", "running")] });
  await waitFor(() => expect(mocks.records).toHaveBeenCalledTimes(1));
  rerender({ executions: [run("a", "running")] });
  rerender({
    executions: [run("a", "running"), run("s", "completed", "stata")],
  });
  await act(async () => undefined);
  expect(mocks.records).toHaveBeenCalledTimes(1);
  rerender({ executions: [run("a", "completed")] });
  await waitFor(() => expect(mocks.records).toHaveBeenCalledTimes(2));
  rerender({ executions: [run("b", "completed")], active: false });
  await act(async () => undefined);
  expect(mocks.records).toHaveBeenCalledTimes(2);
  rerender({ executions: [run("b", "completed")], reopened: 1 });
  await waitFor(() => expect(mocks.records).toHaveBeenCalledTimes(3));
});

it("opens a finished build's result after an earlier try failed", async () => {
  mocks.records.mockImplementation(async () => [configuration("c1")]);
  mocks.mutate.mockRejectedValueOnce(new Error("The project is busy."));
  const executions = [{ id: "a", outcome: "completed", adapter: "latex" }];
  const { result, rerender } = setup({ executions });
  await waitFor(() => expect(mocks.mutate).toHaveBeenCalledTimes(1));
  await act(async () => undefined);
  expect(mocks.mutate).toHaveBeenCalledTimes(1);

  mocks.mutate.mockImplementation(async () => {
    mocks.records.mockImplementation(async () => [
      configuration("c1"),
      {
        id: "build_a",
        revision: 1,
        body: { recordType: "receipt", documentId: null, executionId: "a" },
      },
    ]);
    return {};
  });
  rerender({ executions, reopened: 1 });
  await waitFor(() => expect(result.current.latestBuild).toBe("build_a"));
  expect(mocks.mutate).toHaveBeenCalledTimes(2);
  expect(mocks.mutate).toHaveBeenLastCalledWith("ws", {
    action: "inspectBuild",
    executionId: "a",
  });
});
