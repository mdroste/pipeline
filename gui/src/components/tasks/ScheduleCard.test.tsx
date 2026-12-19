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
    steps: [],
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
  mocks.invoke.mockResolvedValue(schedule);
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
  fireEvent.click(screen.getByRole("button", { name: "Edit timing" }));
  const fields = screen.getAllByRole("spinbutton");
  fireEvent.change(fields[0], { target: { value: "99" } });
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(
    mocks.invoke.mock.calls.some(
      ([command]) => command === "task_update_schedule",
    ),
  ).toBe(false);
  expect(screen.queryByRole("button", { name: "Save schedule" })).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Edit timing" }));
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
  expect(
    screen.getByText(/^Next run .* · The build “Paper” failed$/),
  ).toBeInTheDocument();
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
  fireEvent.click(screen.getByRole("button", { name: "Edit timing" }));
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

it("offers valid recurring rules and labels the calendar schedule's zone", async () => {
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
    fireEvent.click(screen.getByRole("button", { name: "Edit timing" }));
  });
  fireEvent.click(screen.getByRole("combobox", { name: "Start rule" }));
  expect(screen.queryByRole("option", { name: "Now" })).toBeNull();
  expect(screen.queryByRole("option", { name: "Later" })).toBeNull();
  expect(
    screen.getByRole("option", { name: "On a schedule" }),
  ).toBeInTheDocument();
});
