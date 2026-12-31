import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import Detail from "./Detail";
import { template } from "../../lib/taskTemplates";
import type { TaskEvent, TaskRun } from "../../lib/taskTypes";

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));

const run = (revision: number): TaskRun =>
  ({
    id: "run",
    name: "Long automation",
    revision,
    state: "running",
    reason: null,
    createdAt: 1,
    updatedAt: 2,
    dueAt: 1794420000,
    deadlineAt: 9999999999,
    sessionId: null,
    scheduleId: null,
    chain: template("prompt", "Instructions", "auto"),
    scope: {
      sessionId: null,
      conversationTitle: null,
      projectName: null,
      workspaceId: null,
      runtimeRoot: "C:/research",
      profiles: {},
      checks: {},
    },
    inputs: {},
    progress: { actions: 0, receipts: {}, outputs: {}, limitReached: false },
  }) as unknown as TaskRun;

/** The backend: events after a sequence, ascending, 100 at a time. */
let total = 0;
const event = (sequence: number): TaskEvent => ({
  sequence,
  at: 1_700_000_000 + sequence,
  kind: "step",
  detail: `Event ${sequence}`,
});
const eventReads = () =>
  mocks.invoke.mock.calls
    .filter(([command]) => command === "task_events")
    .map(([, args]) => (args as { after: number }).after);

beforeEach(() => {
  total = 0;
  mocks.invoke.mockReset();
  mocks.invoke.mockImplementation(async (command, args) => {
    if (command === "task_events") {
      const { after } = args as { after: number };
      const page: TaskEvent[] = [];
      for (let s = after + 1; s <= Math.min(total, after + 100); s++)
        page.push(event(s));
      return page;
    }
    return null;
  });
});

it("keeps loaded pages of the activity log when the run moves on", async () => {
  total = 150;
  const view = render(
    <Detail run={run(1)} onUpdated={vi.fn()} onClose={vi.fn()} />,
  );
  expect(await screen.findByText("Event 100")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Show more" }));
  expect(await screen.findByText("Event 150")).toBeInTheDocument();
  expect(screen.queryByRole("button", { name: "Show more" })).toBeNull();

  total = 152;
  view.rerender(<Detail run={run(2)} onUpdated={vi.fn()} onClose={vi.fn()} />);
  expect(await screen.findByText("Event 152")).toBeInTheDocument();
  // Nothing was dropped or listed twice, and only new events were read.
  expect(screen.getByText("Event 1")).toBeInTheDocument();
  expect(screen.getAllByText("Event 150")).toHaveLength(1);
  expect(eventReads().at(-1)).toBe(150);
});

it("reads one page per 'Load more' click", async () => {
  total = 250;
  render(<Detail run={run(1)} onUpdated={vi.fn()} onClose={vi.fn()} />);
  expect(await screen.findByText("Event 100")).toBeInTheDocument();
  const more = screen.getByRole("button", { name: "Show more" });
  fireEvent.click(more);
  fireEvent.click(more);
  expect(await screen.findByText("Event 200")).toBeInTheDocument();
  await waitFor(() => expect(more).not.toBeDisabled());
  expect(screen.getAllByText("Event 101")).toHaveLength(1);
  expect(screen.queryByText("Event 201")).toBeNull();
});

it("says how many actions a run has used, once it has started", () => {
  const used = run(1);
  used.progress.actions = 3;
  const props = { onUpdated: vi.fn(), onClose: vi.fn() };
  const view = render(<Detail {...props} run={used} />);
  expect(
    screen.getByText(`3 of ${used.chain.limits.maxActions} actions`),
  ).toBeInTheDocument();
  view.rerender(<Detail {...props} run={{ ...used, state: "draft" }} />);
  expect(screen.queryByText(/^\d+ of \d+ actions$/)).toBeNull();
});
