import { act, cleanup, renderHook, waitFor } from "@testing-library/react";
import { afterEach, expect, it, vi } from "vitest";
import { useRows, type Project } from "./data";
import { taskKey } from "./plan";
import { useActionItems } from "./useActionItems";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
afterEach(cleanup);

const ids = Array.from({ length: 8 }, (_, i) => "project" + i);
function deferred() {
  const waiting: (() => void)[] = [];
  const read = vi.fn(
    (id: string) =>
      new Promise<string>((resolve) => {
        waiting.push(() => resolve(id));
      }),
  );
  return { waiting, read };
}

it("shares queued reads with every live section and caps native work at four", async () => {
  const { read, waiting } = deferred();
  const { result } = renderHook(() => [
    useRows("shared", ids, 1, read),
    useRows("shared", ids, 1, read),
    useRows("shared", ids, 1, read),
  ]);
  await act(async () => {});
  expect(waiting).toHaveLength(4);
  while (waiting.length) {
    expect(waiting.length).toBeLessThanOrEqual(4);
    await act(async () => waiting.shift()!());
  }
  expect(read.mock.calls.map(([id]) => id)).toEqual(ids);
  for (const group of result.current)
    expect([...group.rows.values()].map((r) => r.data)).toEqual(ids);
});

it("drops abandoned reads, keeps shared ones and ignores late responses", async () => {
  const { read, waiting } = deferred();
  const { result, rerender } = renderHook(
    (selected: string[]) => [
      useRows("changing", selected, 1, read),
      useRows("changing", [ids[7]], 1, read),
    ],
    { initialProps: ids },
  );
  await act(async () => {});
  rerender(["other"]);
  while (waiting.length) await act(async () => waiting.shift()!());
  expect(read.mock.calls.map(([id]) => id)).toEqual([
    ...ids.slice(0, 4),
    ids[7],
    "other",
  ]);
  expect([...result.current[0].rows.keys()]).toEqual(["other"]);
  expect(result.current[1].rows.get(ids[7])?.data).toBe(ids[7]);
});

it("shares older due items across sections, independently of a filtered task page", async () => {
  const projects = ["A", "B", "C"].map(
    (id) => ({ id, nextTask: {} }) as Project,
  );
  const due = {
    [taskKey("A", "old")]: 1,
    [taskKey("B", "old")]: 2,
    [taskKey("B", "deleted")]: 3,
    [taskKey("elsewhere", "outside")]: 4,
  };
  const recent = Array.from({ length: 500 }, (_, n) => ({ id: String(n) }));
  const cursor = { id: "499", updatedAt: "2026-01-01" };
  let completed = false;
  invoke.mockImplementation(
    async (cmd, { workspaceId, before, query, status }) => {
      if (cmd !== "workbench_project_tasks" || status !== "open")
        throw Error(cmd);
      if (workspaceId === "A" && !before && !query)
        return { records: recent, nextCursor: cursor };
      return {
        records: completed ? [] : [{ id: "old", workspaceId }],
        nextCursor: null,
      };
    },
  );
  const { result, rerender } = renderHook(
    (revision: number) => [
      useActionItems(projects, due, revision, { onlyDue: true }),
      useActionItems(projects, due, revision, { onlyDue: true }),
      useActionItems(projects.slice(0, 1), due, revision, { query: "old" }),
    ],
    { initialProps: 0 },
  );
  await waitFor(() =>
    expect(result.current.every((v) => !v.pending)).toBe(true),
  );
  expect(invoke).toHaveBeenCalledTimes(4);
  expect(invoke).toHaveBeenCalledWith("workbench_project_tasks", {
    workspaceId: "A",
    before: cursor,
    query: "",
    status: "open",
  });
  for (const { rows } of result.current.slice(0, 2)) {
    expect([...rows.keys()]).toEqual(["A", "B"]);
    expect(rows.get("A")?.data?.records[500].id).toBe("old");
    expect(rows.get("B")?.data?.records.map((r) => r.id)).toEqual(["old"]);
  }
  expect(result.current[2].rows.get("A")?.data?.records).toHaveLength(1);
  completed = true;
  rerender(1);
  await waitFor(() =>
    expect(result.current.every((v) => !v.pending)).toBe(true),
  );
  for (const { rows } of result.current)
    for (const row of rows.values())
      expect(row.data?.records.some((r) => r.id === "old")).toBe(false);
});
