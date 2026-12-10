import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import { Timing } from "./Timing";
import { eventDescription } from "./schedulePresentation";
import type { Trigger } from "../../lib/taskTypes";

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));

beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.invoke.mockImplementation(async (command: string) =>
    command === "workbench_list_execution_profiles"
      ? [
          { id: "profile_tables", name: "Main tables", adapter: "stata" },
          { id: "profile_paper", name: "Paper", adapter: "latex" },
        ]
      : [],
  );
});

function Harness({
  start = { kind: "now" },
  workspaceId = "project",
  changes,
}: {
  start?: Trigger;
  workspaceId?: string | null;
  changes: (trigger: Trigger) => void;
}) {
  const [value, setValue] = useState<Trigger>(start);
  return (
    <Timing
      value={value}
      workspaceId={workspaceId}
      onChange={(next) => {
        changes(next);
        setValue(next);
      }}
    />
  );
}

it("offers starting when something happens in the conversation's project", async () => {
  const changes = vi.fn();
  render(<Harness changes={changes} />);
  fireEvent.change(screen.getByRole("combobox", { name: "Start rule" }), {
    target: { value: "event" },
  });
  expect(changes).toHaveBeenLastCalledWith({
    kind: "event",
    on: { event: "build", outcome: "any" },
    settleSeconds: 60,
  });
  expect(
    screen.getByRole("option", { name: "When something happens" }),
  ).toBeInTheDocument();
  expect(
    screen.getByText(/A build you stop doesn’t count/),
  ).toBeInTheDocument();
  expect(screen.getByText(/\{\{input:event\}\}/)).toBeInTheDocument();
  // Only builds succeeded or failed.
  fireEvent.change(screen.getByRole("combobox", { name: "Outcome" }), {
    target: { value: "failed" },
  });
  expect(changes).toHaveBeenLastCalledWith(
    expect.objectContaining({ on: { event: "build", outcome: "failed" } }),
  );
  // After a run of one saved run profile. Builds are not run profiles.
  fireEvent.change(screen.getByRole("combobox", { name: "Event" }), {
    target: { value: "run" },
  });
  const profile = screen.getByRole("combobox", { name: "Run profile" });
  await waitFor(() =>
    expect(
      screen.getByRole("option", { name: "Main tables" }),
    ).toBeInTheDocument(),
  );
  expect(screen.queryByRole("option", { name: "Paper" })).toBeNull();
  fireEvent.change(profile, { target: { value: "profile_tables" } });
  expect(changes).toHaveBeenLastCalledWith(
    expect.objectContaining({
      on: {
        event: "run",
        profileId: "profile_tables",
        profileName: "Main tables",
        outcome: "failed",
      },
    }),
  );
  expect(mocks.invoke).toHaveBeenCalledWith(
    "workbench_list_execution_profiles",
    { workspaceId: "project" },
  );
  // When files change, and how long to wait after the first one.
  fireEvent.change(screen.getByRole("combobox", { name: "Event" }), {
    target: { value: "files" },
  });
  fireEvent.change(screen.getByRole("textbox", { name: "File pattern" }), {
    target: { value: "tables/*.tex" },
  });
  const wait = screen.getByRole("spinbutton", { name: "Seconds to wait" });
  fireEvent.change(wait, { target: { value: "2" } });
  fireEvent.blur(wait);
  expect(changes).toHaveBeenLastCalledWith({
    kind: "event",
    on: { event: "files", pattern: "tables/*.tex" },
    settleSeconds: 10,
  });
  expect(screen.getByText(/every 30 seconds/)).toBeInTheDocument();
  fireEvent.change(screen.getByRole("combobox", { name: "Event" }), {
    target: { value: "commits" },
  });
  expect(changes).toHaveBeenLastCalledWith(
    expect.objectContaining({ on: { event: "commits" } }),
  );
  expect(screen.getByText(/never checks on its own/)).toBeInTheDocument();
  // There are no clock times to look up.
  expect(
    mocks.invoke.mock.calls.filter(
      ([command]) => command === "task_preview_times",
    ),
  ).toHaveLength(1);
});

it("asks for a conversation in a project before it can watch one", () => {
  render(
    <Harness
      start={{
        kind: "event",
        on: { event: "commits" },
        settleSeconds: 60,
      }}
      workspaceId={null}
      changes={vi.fn()}
    />,
  );
  expect(
    screen.getByText(/Choose a conversation in a project/),
  ).toBeInTheDocument();
});

it("keeps a saved profile that is gone, and says so", async () => {
  render(
    <Harness
      start={{
        kind: "event",
        on: {
          event: "run",
          profileId: "profile_old",
          profileName: "Old tables",
          outcome: "any",
        },
        settleSeconds: 60,
      }}
      changes={vi.fn()}
    />,
  );
  expect(
    await screen.findByText(/no longer in the project/),
  ).toBeInTheDocument();
  expect(
    screen.getByRole("option", { name: "Old tables (not found)" }),
  ).toBeInTheDocument();
});

it("describes each event in a sentence", () => {
  expect(
    eventDescription({ event: "build", outcome: "any" }, "Port Harlan"),
  ).toBe("After each build in Port Harlan");
  expect(eventDescription({ event: "build", outcome: "failed" }, null)).toBe(
    "After each failed build in its project",
  );
  expect(
    eventDescription(
      {
        event: "run",
        profileId: "p",
        profileName: "Main tables",
        outcome: "succeeded",
      },
      "Port Harlan",
    ),
  ).toBe("After each successful run of “Main tables” in Port Harlan");
  expect(
    eventDescription({ event: "run", outcome: "any" }, "Port Harlan"),
  ).toBe("After each run in Port Harlan");
  expect(
    eventDescription({ event: "files", pattern: "output/**" }, "Port Harlan"),
  ).toBe("When files matching output/** change in Port Harlan");
  expect(eventDescription({ event: "commits" }, "Port Harlan")).toBe(
    "When new commits arrive in Port Harlan",
  );
});
