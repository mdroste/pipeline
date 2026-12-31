import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { choose } from "./selectTesting";
import { beforeEach, expect, it, vi } from "vitest";
import ScheduleCard from "./ScheduleCard";
import { type Schedule } from "../../lib/taskTypes";
import { localZone, scheduledTime } from "./schedulePresentation";

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), confirm: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("../DialogService", () => ({ confirmDialog: mocks.confirm }));

const schedule: Schedule = {
  id: "weekly",
  revision: 4,
  name: "Weekly review",
  enabled: true,
  chain: {
    schemaVersion: 1,
    name: "Weekly review",
    description: "",
    limits: { maxActions: 64, deadlineHours: 168, actionTimeoutSecs: 7200 },
    steps: [{ id: "digest", label: "Gather", kind: "digest" }],
  },
  scope: {
    sessionId: "conversation",
    workspaceId: "project",
    runtimeRoot: "/project",
    profiles: {},
    checks: {},
  },
  trigger: { kind: "interval", seconds: 3600, anchor: 0 },
  nextDueAt: 1000,
};

beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.invoke.mockImplementation(async (command: string) =>
    ["list_profiles", "task_sessions", "task_preview_times"].includes(command)
      ? []
      : schedule,
  );
  mocks.confirm.mockReset();
});

it("rebinds a schedule to its conversation without changing its timing", async () => {
  const updated = vi.fn();
  render(
    <ScheduleCard schedule={schedule} onUpdated={updated} onError={vi.fn()} />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Actions for Weekly review" }),
  );
  fireEvent.click(
    screen.getByRole("menuitem", {
      name: /^Use current conversation settings/,
    }),
  );
  await waitFor(() => expect(updated).toHaveBeenCalledOnce());
  expect(mocks.invoke).toHaveBeenCalledWith("task_update_schedule", {
    id: "weekly",
    revision: 4,
    enabled: true,
    trigger: null,
    refresh: true,
  });
});

it("shows why a refresh was refused", async () => {
  const failed = vi.fn();
  mocks.invoke.mockRejectedValue("Prepare a new schedule.");
  render(
    <ScheduleCard schedule={schedule} onUpdated={vi.fn()} onError={failed} />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "Actions for Weekly review" }),
  );
  fireEvent.click(
    screen.getByRole("menuitem", {
      name: /^Use current conversation settings/,
    }),
  );
  await waitFor(() =>
    expect(failed).toHaveBeenCalledWith("Prepare a new schedule."),
  );
});

it("offers no refresh for a schedule without a conversation", () => {
  render(
    <ScheduleCard
      schedule={{ ...schedule, scope: { ...schedule.scope, sessionId: null } }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
    />,
  );
  expect(
    screen.queryByRole("menuitem", {
      name: /^Use current conversation settings/,
    }),
  ).not.toBeInTheDocument();
});

it("shows what holds a schedule back instead of a past run time", () => {
  const open = vi.fn();
  render(
    <ScheduleCard
      schedule={{
        ...schedule,
        blockingRun: { id: "previous", state: "attention" },
      }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
      onOpenRun={open}
    />,
  );
  expect(
    screen.getByText("Waiting for the previous run · Needs you"),
  ).toBeInTheDocument();
  expect(screen.queryByText(/^Next run/)).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Open previous run" }));
  expect(open).toHaveBeenCalledWith("previous");
});

it("keeps the next run time while the current run is on schedule", () => {
  render(
    <ScheduleCard
      schedule={{
        ...schedule,
        nextDueAt: Math.floor(Date.now() / 1000) + 3600,
        blockingRun: { id: "current", state: "running" },
      }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
      onOpenRun={vi.fn()}
    />,
  );
  expect(screen.getByText(/^Next run/)).toBeInTheDocument();
  expect(
    screen.queryByRole("button", { name: "Open previous run" }),
  ).not.toBeInTheDocument();
});

it("deletes a schedule only after confirmation", async () => {
  const updated = vi.fn();
  mocks.confirm.mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  render(
    <ScheduleCard schedule={schedule} onUpdated={updated} onError={vi.fn()} />,
  );
  const remove = () => {
    fireEvent.click(
      screen.getByRole("button", { name: "Actions for Weekly review" }),
    );
    fireEvent.click(screen.getByRole("menuitem", { name: "Delete schedule…" }));
  };
  remove();
  await waitFor(() => expect(mocks.confirm).toHaveBeenCalledOnce());
  expect(mocks.invoke).not.toHaveBeenCalled();
  remove();
  await waitFor(() => expect(updated).toHaveBeenCalledOnce());
  expect(mocks.invoke).toHaveBeenCalledWith("task_delete_schedule", {
    id: "weekly",
    revision: 4,
  });
});

it("offers the blocking run when the due time passes with the card open", () => {
  vi.useFakeTimers();
  try {
    vi.setSystemTime(1000000);
    render(
      <ScheduleCard
        schedule={{
          ...schedule,
          nextDueAt: 1060,
          blockingRun: { id: "prior", state: "waiting" },
        }}
        onUpdated={vi.fn()}
        onError={vi.fn()}
        onOpenRun={vi.fn()}
      />,
    );
    expect(screen.queryByText("Open previous run")).toBeNull();
    act(() => vi.advanceTimersByTime(61000));
    expect(screen.getByText("Open previous run")).toBeInTheDocument();
  } finally {
    vi.useRealTimers();
  }
});

it("cancels a timing edit without saving and restores the saved timing", () => {
  render(
    <ScheduleCard schedule={schedule} onUpdated={vi.fn()} onError={vi.fn()} />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Edit Weekly review" }));
  expect(
    screen.getByRole("textbox", { name: "Automation name" }),
  ).toHaveFocus();
  const fields = screen.getAllByRole("spinbutton");
  fireEvent.change(fields[0], { target: { value: "99" } });
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(
    mocks.invoke.mock.calls.some(
      ([command]) => command === "task_update_schedule",
    ),
  ).toBe(false);
  expect(screen.queryByRole("button", { name: "Save schedule" })).toBeNull();
  expect(
    screen.getByRole("button", { name: "Edit Weekly review" }),
  ).toHaveFocus();
  expect(mocks.invoke).not.toHaveBeenCalledWith(
    "task_run_schedule",
    expect.anything(),
  );
  fireEvent.click(screen.getByRole("button", { name: "Edit Weekly review" }));
  expect(screen.getAllByRole("spinbutton")[0]).not.toHaveValue(99);
});

const afterBuilds: Schedule = {
  ...schedule,
  name: "Check the paper",
  scope: { ...schedule.scope, projectName: "Port Harlan" },
  trigger: {
    kind: "event",
    on: { event: "build", outcome: "any" },
    settleSeconds: 60,
  },
  nextDueAt: null,
};

it("describes an event schedule and what its next run answers", () => {
  const { rerender } = render(
    <ScheduleCard
      schedule={afterBuilds}
      onUpdated={vi.fn()}
      onError={vi.fn()}
    />,
  );
  expect(
    screen.getByText("After each build in Port Harlan"),
  ).toBeInTheDocument();
  expect(screen.queryByText(/^Next run/)).not.toBeInTheDocument();
  // A run in progress with nothing waiting holds nothing back.
  rerender(
    <ScheduleCard
      schedule={{
        ...afterBuilds,
        blockingRun: { id: "current", state: "running" },
      }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
      onOpenRun={vi.fn()}
    />,
  );
  expect(screen.queryByText(/^Waiting for the previous run/)).toBeNull();
  const pendingEvent = {
    kind: "build" as const,
    summary: "The build “Paper” failed",
    at: 100,
    count: 1,
  };
  rerender(
    <ScheduleCard
      schedule={{
        ...afterBuilds,
        nextDueAt: Math.floor(Date.now() / 1000) + 60,
        pendingEvent,
      }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
    />,
  );
  expect(screen.getByText(/^Next run /)).toHaveTextContent(localZone());
  expect(screen.getByText(pendingEvent.summary)).toBeVisible();
  rerender(
    <ScheduleCard
      schedule={{
        ...afterBuilds,
        nextDueAt: 100,
        pendingEvent,
        blockingRun: { id: "current", state: "running" },
      }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
      onOpenRun={vi.fn()}
    />,
  );
  expect(
    screen.getByText(/^Waiting for the previous run · /),
  ).toBeInTheDocument();
  rerender(
    <ScheduleCard
      schedule={{ ...afterBuilds, enabled: false }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
    />,
  );
  expect(screen.getByText("Paused")).toBeInTheDocument();
  expect(
    screen.getByText("After each build in Port Harlan"),
  ).toBeInTheDocument();
});

it("links the actual blocking run for a pending event and keeps the latest outcome distinct", async () => {
  const open = vi.fn().mockResolvedValue(undefined);
  const blocked: Schedule = {
    ...afterBuilds,
    pendingEvent: {
      kind: "build",
      summary: "Two builds finished",
      at: 100,
      count: 2,
    },
    nextDueAt: 160,
    blockingRun: { id: "unresolved", state: "attention" },
    lastRun: { id: "latest", state: "finished", updatedAt: 120 },
  };
  const updated = vi.fn();
  const card = (s: Schedule) => (
    <ScheduleCard
      schedule={s}
      onOpenRun={open}
      onUpdated={updated}
      onError={vi.fn()}
    />
  );
  const view = render(card(blocked));
  expect(screen.getByText("Two builds finished")).toBeVisible();
  expect(
    screen.getByText("Waiting for the previous run · Needs you"),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: /^Last run .*Finished$/ }),
  ).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Open previous run" }));
  expect(open).toHaveBeenCalledWith("unresolved");
  expect(mocks.invoke).not.toHaveBeenCalled();

  view.rerender(card({ ...blocked, enabled: false }));
  expect(screen.getByText("Paused")).toBeVisible();
  expect(screen.queryByText("Two builds finished")).toBeNull();
  expect(screen.queryByText(/^Waiting for the previous run/)).toBeNull();
  expect(
    screen.queryByRole("button", { name: "Open previous run" }),
  ).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Resume" }));
  await waitFor(() => expect(updated).toHaveBeenCalledOnce());
  expect(mocks.invoke).toHaveBeenCalledWith("task_update_schedule", {
    id: "weekly",
    revision: 4,
    enabled: true,
    trigger: null,
    refresh: false,
  });
});

it("shows an unresolved run once and reports failure to open it", async () => {
  const failed = vi.fn();
  render(
    <ScheduleCard
      schedule={{
        ...schedule,
        blockingRun: { id: "prior", state: "running" },
        lastRun: { id: "prior", state: "running", updatedAt: 100 },
      }}
      onError={failed}
      onUpdated={vi.fn()}
      onOpenRun={async () => {
        throw new Error("Run unavailable.");
      }}
    />,
  );
  expect(
    screen.getByText("Waiting for the previous run · Running"),
  ).toBeVisible();
  expect(screen.queryByText(/^Last run/)).toBeNull();
  expect(screen.getByRole("button", { name: "Past runs" })).toHaveAttribute(
    "aria-expanded",
    "false",
  );
  fireEvent.click(screen.getByRole("button", { name: "Open previous run" }));
  await waitFor(() => expect(failed).toHaveBeenCalledWith("Run unavailable."));
});

it("pauses, retimes, and deletes an event schedule like any other", async () => {
  const updated = vi.fn();
  mocks.confirm.mockResolvedValue(true);
  render(
    <ScheduleCard
      schedule={afterBuilds}
      onUpdated={updated}
      onError={vi.fn()}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Pause" }));
  await waitFor(() => expect(updated).toHaveBeenCalledTimes(1));
  expect(mocks.invoke).toHaveBeenLastCalledWith("task_update_schedule", {
    id: "weekly",
    revision: 4,
    enabled: false,
    trigger: null,
    refresh: false,
  });
  fireEvent.click(screen.getByRole("button", { name: "Edit Check the paper" }));
  await choose(
    screen.getByRole("combobox", { name: "Event" }),
    "When files change",
  );
  expect(screen.getByRole("textbox", { name: "File pattern" })).toHaveValue(
    "output/**",
  );
  fireEvent.click(screen.getByRole("button", { name: "Save schedule" }));
  await waitFor(() => expect(updated).toHaveBeenCalledTimes(2));
  expect(mocks.invoke).toHaveBeenLastCalledWith("task_update_schedule", {
    id: "weekly",
    revision: 4,
    enabled: true,
    trigger: {
      kind: "event",
      on: { event: "files", pattern: "output/**" },
      settleSeconds: 60,
    },
    refresh: false,
    // Steps that didn't change aren't sent, so nothing is prepared again.
    edit: { afterFailure: "wait" },
  });
  expect(
    mocks.invoke.mock.calls.some(
      ([command]) => command === "task_preview_times",
    ),
  ).toBe(false);
  fireEvent.click(
    screen.getByRole("button", { name: "Actions for Check the paper" }),
  );
  fireEvent.click(screen.getByRole("menuitem", { name: "Delete schedule…" }));
  await waitFor(() => expect(updated).toHaveBeenCalledTimes(3));
  expect(mocks.invoke).toHaveBeenLastCalledWith("task_delete_schedule", {
    id: "weekly",
    revision: 4,
  });
});

it("offers valid recurring rules and labels the calendar schedule’s zone", async () => {
  mocks.invoke.mockResolvedValue([]);
  render(
    <ScheduleCard
      schedule={{
        ...schedule,
        trigger: {
          kind: "calendar",
          timezone: "America/New_York",
          hour: 9,
          minute: 0,
          weekdays: [0],
        },
      }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
    />,
  );
  expect(screen.getByText(/Next run .*America\/New_York/)).toBeVisible();
  await act(async () => {
    fireEvent.click(screen.getByRole("button", { name: "Edit Weekly review" }));
  });
  expect(screen.queryByRole("radio", { name: "Now" })).toBeNull();
  expect(screen.queryByRole("radio", { name: "Once" })).toBeNull();
  expect(screen.getByRole("radio", { name: "Repeat" })).toBeChecked();
  expect(screen.getByRole("radio", { name: "Weekly" })).toBeChecked();
  expect(screen.getByRole("radio", { name: "After an event" })).toBeEnabled();
});

it("shows the next occurrence and previous outcome in the schedule’s zone over the autumn transition", () => {
  const timezone = "America/New_York";
  const previous = Date.parse("2026-10-25T05:30:00Z") / 1000;
  const after = Date.parse("2026-11-08T06:30:00Z") / 1000;
  const card = (at: number) => (
    <ScheduleCard
      schedule={{
        ...schedule,
        trigger: {
          kind: "calendar",
          timezone,
          hour: 1,
          minute: 30,
          weekdays: [6],
        },
        nextDueAt: at,
        lastRun: { id: "prior", state: "finished", updatedAt: previous },
        scope: { ...schedule.scope, projectName: "Port Harlan" },
      }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
    />
  );
  const first = Date.parse("2026-11-01T05:30:00Z") / 1000;
  const view = render(card(first));
  expect(screen.getByText("Every Sunday · Port Harlan")).toBeVisible();
  expect(screen.getByText(/^Next run/)).toHaveTextContent(
    `Next run ${scheduledTime(first, timezone)} · America/New_York (GMT-4)`,
  );
  expect(screen.getByText(/^Last run/)).toHaveTextContent(
    `Last run ${scheduledTime(previous, timezone)} · Finished`,
  );
  view.rerender(card(after));
  expect(screen.getByText(/^Next run/)).toHaveTextContent(
    `Next run ${scheduledTime(after, timezone)} · America/New_York (GMT-5)`,
  );
});

it("runs only from the action menu, unless an earlier run holds it back", async () => {
  const updated = vi.fn();
  const { rerender } = render(
    <ScheduleCard schedule={schedule} onUpdated={updated} onError={vi.fn()} />,
  );
  expect(screen.queryByRole("button", { name: "Run now" })).toBeNull();
  fireEvent.click(screen.getByRole("article"));
  const menu = screen.getByRole("button", {
    name: "Actions for Weekly review",
  });
  fireEvent.click(menu);
  expect(screen.queryByRole("menuitem", { name: "Pause" })).toBeNull();
  expect(screen.queryByRole("menuitem", { name: "Edit" })).toBeNull();
  expect(mocks.invoke).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("menuitem", { name: "Run now" }));
  await waitFor(() => expect(updated).toHaveBeenCalledOnce());
  expect(mocks.invoke).toHaveBeenLastCalledWith("task_run_schedule", {
    id: "weekly",
    revision: 4,
  });
  rerender(
    <ScheduleCard
      schedule={{ ...schedule, blockingRun: { id: "now", state: "running" } }}
      onUpdated={updated}
      onError={vi.fn()}
    />,
  );
  expect(screen.queryByRole("button", { name: "Run now" })).toBeNull();
  fireEvent.click(menu);
  const blocked = screen.getByRole("menuitem", { name: /^Run now/ });
  expect(blocked).toBeDisabled();
  fireEvent.click(blocked);
  expect(
    mocks.invoke.mock.calls.filter(
      ([command]) => command === "task_run_schedule",
    ),
  ).toHaveLength(1);
});

it("lists its past runs from the last one and opens the one chosen", async () => {
  const open = vi.fn();
  mocks.invoke.mockImplementation(async (command: string) =>
    command === "task_schedule_runs"
      ? [
          {
            id: "run-2",
            state: "failed",
            reason: "arXiv did not respond",
            createdAt: 200,
            updatedAt: 210,
          },
          {
            id: "run-1",
            state: "finished",
            reason: "All steps completed",
            createdAt: 100,
            updatedAt: 110,
          },
        ]
      : [],
  );
  render(
    <ScheduleCard
      schedule={{
        ...schedule,
        lastRun: { id: "run-2", state: "failed", updatedAt: 210 },
      }}
      onUpdated={vi.fn()}
      onError={vi.fn()}
      onOpenRun={open}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: /^Last run .*Failed$/ }));
  const failed = await screen.findByRole("button", {
    name: /arXiv did not respond/,
  });
  expect(screen.queryByText("All steps completed")).toBeNull();
  fireEvent.click(failed);
  expect(open).toHaveBeenCalledWith("run-2");
});

it("saves new steps and what a failed run does", async () => {
  const updated = vi.fn();
  mocks.invoke.mockResolvedValue([]);
  const steps: Schedule["chain"]["steps"] = [
    { id: "ask", label: "Compare", kind: "workspace", prompt: "Compare" },
  ];
  render(
    <ScheduleCard
      schedule={{ ...schedule, chain: { ...schedule.chain, steps } }}
      onUpdated={updated}
      onError={vi.fn()}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Edit Weekly review" }));
  fireEvent.click(screen.getByRole("button", { name: /^Compare/ }));
  fireEvent.change(screen.getByRole("textbox", { name: "Prompt" }), {
    target: { value: "Compare with last week" },
  });
  await choose(
    screen.getByRole("combobox", { name: "If a run fails" }),
    "Start the next run anyway",
  );
  fireEvent.click(screen.getByRole("button", { name: "Save schedule" }));
  await waitFor(() => expect(updated).toHaveBeenCalledOnce());
  expect(mocks.invoke).toHaveBeenLastCalledWith(
    "task_update_schedule",
    expect.objectContaining({
      edit: {
        afterFailure: "continue",
        chain: expect.objectContaining({
          steps: [
            expect.objectContaining({ prompt: "Compare with last week" }),
          ],
        }),
      },
    }),
  );
});

it("keeps an open edit through Pause, and says when leaving would lose it", async () => {
  const dirty = vi.fn();
  const steps: Schedule["chain"]["steps"] = [
    { id: "ask", label: "Compare", kind: "workspace", prompt: "Compare" },
  ];
  const saved = { ...schedule, chain: { ...schedule.chain, steps } };
  const card = (current: Schedule) => (
    <ScheduleCard
      key={current.id}
      schedule={current}
      onUpdated={vi.fn()}
      onError={vi.fn()}
      onDirtyChange={dirty}
    />
  );
  const { rerender } = render(card(saved));
  fireEvent.click(screen.getByRole("button", { name: "Edit Weekly review" }));
  expect(dirty).toHaveBeenLastCalledWith(false);
  fireEvent.click(screen.getByRole("button", { name: /^Compare/ }));
  const prompt = () => screen.getByRole("textbox", { name: "Prompt" });
  fireEvent.change(prompt(), { target: { value: "Compare with last week" } });
  expect(dirty).toHaveBeenLastCalledWith(true);
  fireEvent.click(screen.getByRole("button", { name: "Pause" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenCalledWith(
      "task_update_schedule",
      expect.objectContaining({ enabled: false }),
    ),
  );
  rerender(card({ ...saved, enabled: false, revision: 5 }));
  expect(prompt()).toHaveValue("Compare with last week");
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Save schedule" })).toBeEnabled(),
  );
  fireEvent.click(screen.getByRole("button", { name: "Save schedule" }));
  await waitFor(() =>
    expect(mocks.invoke).toHaveBeenLastCalledWith(
      "task_update_schedule",
      expect.objectContaining({ revision: 5, enabled: false }),
    ),
  );
  await waitFor(() => expect(dirty).toHaveBeenLastCalledWith(false));
});
