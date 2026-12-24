/** What a run shows once it has something to say: its results, a step that is
 * trying again, and Run again. */
import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { template } from "../../lib/taskTemplates";
import type { Chain, Json, Receipt, TaskRun } from "../../lib/taskTypes";
import Detail from "./Detail";

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));

const receipt = (stepId: string, output: Json, rest = {}): Receipt => ({
  address: stepId,
  stepId,
  label: `Step ${stepId}`,
  state: "completed",
  operation: `op-${stepId}`,
  startedAt: 1,
  finishedAt: 2,
  wakeAt: null,
  output,
  error: null,
  ...rest,
});
const run = (
  chain: Chain,
  receipts: Receipt[],
  rest: Partial<TaskRun> = {},
): TaskRun => ({
  id: "run",
  revision: 3,
  name: "Weekly scan",
  state: "finished",
  reason: null,
  createdAt: 1,
  updatedAt: 2,
  dueAt: null,
  deadlineAt: 9e9,
  sessionId: "session",
  scheduleId: null,
  scope: {
    sessionId: "session",
    workspaceId: "ws",
    runtimeRoot: "/project",
    profiles: {},
    checks: {},
  },
  chain,
  inputs: { __trigger: { kind: "now" }, paper: "draft" },
  progress: {
    receipts: Object.fromEntries(receipts.map((r) => [r.address, r])),
    outputs: {},
    actions: receipts.length,
    limitReached: false,
  },
  ...rest,
});
const results = () => within(screen.getByRole("region", { name: "Results" }));

beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.invoke.mockImplementation(async (command: string) =>
    command === "task_prepare"
      ? { id: "again" }
      : command === "task_run_schedule"
        ? { id: "scheduled" }
        : command === "task_schedules"
          ? [{ id: "weekly", revision: 7 }]
          : [],
  );
});

it("lists an assistant's reply and opens its conversation", () => {
  const open = vi.fn();
  render(
    <Detail
      run={run(template("prompt", "Compare", ""), [
        receipt("followup", { state: "completed", answer: "The gap closed." }),
      ])}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
      onConversation={open}
    />,
  );
  expect(results().getByText("The gap closed.")).toBeVisible();
  fireEvent.click(results().getByRole("button", { name: "Open reply" }));
  expect(open).toHaveBeenCalledWith("session");
});

it("says why a run's conversation couldn't open", async () => {
  render(
    <Detail
      run={run(template("prompt", "Compare", ""), [
        receipt("followup", { state: "completed", answer: "The gap closed." }),
      ])}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
      onConversation={() =>
        Promise.reject({
          code: "not_found",
          message: "This conversation was deleted.",
        })
      }
    />,
  );
  for (const name of ["Open reply", "Open conversation"]) {
    fireEvent.click(screen.getByRole("button", { name }));
    expect(
      await screen.findByText(/This conversation was deleted\./),
    ).toBeVisible();
    expect(screen.queryByText(/object Object/)).toBeNull();
  }
});

it("lists a reply that became the paper once, as the paper", () => {
  const paper = { kind: "artifact", filename: "paper.md" };
  render(
    <Detail
      run={run(template("review", "An idea", "auto"), [
        receipt("draft", { answer: "# The whole paper" }),
        receipt("initialPaper", paper),
      ])}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  expect(results().getByText("paper.md")).toBeVisible();
  expect(results().queryByText("# The whole paper")).toBeNull();
});

it("points to the edits a LaTeX revision left to accept", () => {
  render(
    <Detail
      run={run(template("review", "", "auto", 2, "paper/main.tex"), [
        receipt("revisedPaper", { kind: "artifactTree", filename: "main" }),
      ])}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
    />,
  );
  expect(results().getByText("Edits to the paper")).toBeVisible();
});

it("shows when a step tries again, and can try now", async () => {
  const updated = vi.fn();
  render(
    <Detail
      run={run(
        template("prompt", "Compare", ""),
        [
          receipt("followup", null, {
            state: "retrying",
            error: "arXiv did not respond",
            wakeAt: 4_000_000_000,
          }),
        ],
        { state: "waiting" },
      )}
      onUpdated={updated}
      onClose={vi.fn()}
    />,
  );
  expect(screen.getByText("Trying again")).toBeVisible();
  // It is not a problem to report while Pipeline is still handling it.
  expect(screen.queryByRole("button", { name: /Report/ })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Try now" }));
  await waitFor(() => expect(updated).toHaveBeenCalledOnce());
  expect(mocks.invoke).toHaveBeenCalledWith("task_control", {
    id: "run",
    revision: 3,
    action: "tryNow",
  });
});

it("prepares a finished run again without its old timing", async () => {
  const again = vi.fn();
  render(
    <Detail
      run={run(template("prompt", "Compare", ""), [])}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
      onRunAgain={again}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Run again" }));
  await waitFor(() => expect(again).toHaveBeenCalledWith({ id: "again" }));
  const [, args] = mocks.invoke.mock.calls.find(
    ([command]) => command === "task_prepare",
  )!;
  expect(args.request).toMatchObject({
    sessionId: "session",
    inputs: { paper: "draft" },
    trigger: { kind: "now" },
  });
  expect(args.request.inputs).not.toHaveProperty("__trigger");
});

it("runs its schedule again when the schedule is still there", async () => {
  const again = vi.fn();
  render(
    <Detail
      run={run(template("prompt", "Compare", ""), [], { scheduleId: "weekly" })}
      onUpdated={vi.fn()}
      onClose={vi.fn()}
      onRunAgain={again}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Run again" }));
  await waitFor(() => expect(again).toHaveBeenCalledWith({ id: "scheduled" }));
  expect(mocks.invoke).toHaveBeenCalledWith("task_run_schedule", {
    id: "weekly",
    revision: 7,
  });
});
