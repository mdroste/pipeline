import { act, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import ProjectRunDock from "./ProjectRunDock";
import { appEvents } from "../../lib/appEvents";
import type { ResearchExecution } from "../../lib/workbench/executionTypes";

const mocks = vi.hoisted(() => ({
  listExecutions: vi.fn(),
  executionSummary: vi.fn(),
  cancelExecution: vi.fn(),
  executionOutput: vi.fn(async () => ({
    stderr: 'File "/study/analysis.py", line 12, in plot\nValueError: no rows',
    stdout: null,
  })),
  log: vi.fn(),
}));
vi.mock("../../lib/workbench/executionClient", () => ({
  executionClient: mocks,
}));
vi.mock("../../lib/studioClient", () => ({ studioClient: mocks }));
vi.mock("../research-panel/ExecutionEvidence", () => ({
  default: () => <span>Saved outputs</span>,
}));

const run = (outcome: ResearchExecution["outcome"] = "running", id = "run") =>
  ({
    id,
    outcome,
    profileId: "profile",
    command: ["python", "analysis.py"],
    cwd: "/study",
    validation: {},
    outputManifest: {},
    exitStatus: outcome === "completed" ? 0 : null,
    createdAt: "2026-12-01T12:00:00Z",
  }) as ResearchExecution;
const props = {
  workspaceId: "ws",
  runId: "run",
  path: "analysis.py",
  active: true,
  onClose: vi.fn(),
};
const advance = (ms = 0) => act(() => vi.advanceTimersByTimeAsync(ms));

beforeEach(() => {
  vi.useFakeTimers();
  vi.clearAllMocks();
  localStorage.clear();
  mocks.listExecutions.mockResolvedValue([run()]);
  // A single-run read returns what the list mock would show for that run.
  mocks.executionSummary.mockImplementation(async (ws: string, id: string) => {
    const all: ResearchExecution[] =
      (await mocks.listExecutions.getMockImplementation()?.(ws)) ?? [];
    return all.find((item) => item.id === id) ?? null;
  });
  mocks.cancelExecution.mockResolvedValue(undefined);
  mocks.log.mockImplementation(async (_ws, id, stream, offset) =>
    offset
      ? { text: "", nextOffset: offset, truncated: false }
      : { text: `${id} ${stream} line\n`, nextOffset: 20, truncated: false },
  );
});
afterEach(() => vi.useRealTimers());

it("reveals a collapsed output pane when the same run is requested again", async () => {
  const view = render(<ProjectRunDock {...props} request={1} />);
  await advance();
  fireEvent.keyDown(
    screen.getByRole("separator", { name: "Resize run output" }),
    { key: "ArrowUp" },
  );
  expect(localStorage.getItem("pipeline.files.outputHeight")).toBe("248");
  fireEvent.click(
    screen.getByRole("button", { name: /^(Expand|Collapse) output$/ }),
  );
  expect(
    screen.getByRole("button", { name: /^(Expand|Collapse) output$/ }),
  ).toHaveAttribute("aria-expanded", "false");
  view.rerender(<ProjectRunDock {...props} request={2} />);
  expect(
    screen.getByRole("button", { name: /^(Expand|Collapse) output$/ }),
  ).toHaveAttribute("aria-expanded", "true");
  expect(
    screen.getByRole("separator", { name: "Resize run output" }),
  ).toHaveAttribute("aria-valuenow", "248");
});

it("streams output beside code, pauses when hidden, and stops polling completed runs", async () => {
  const view = render(<ProjectRunDock {...props} />);
  await advance();
  expect(screen.getByLabelText("Job log")).toHaveTextContent("run stdout line");
  fireEvent.click(screen.getByRole("button", { name: "Errors and warnings" }));
  await advance();
  expect(screen.getByLabelText("Job log")).toHaveTextContent("run stderr line");
  fireEvent.click(
    screen.getByRole("button", { name: /^(Expand|Collapse) output$/ }),
  );
  const calls = mocks.log.mock.calls.length;
  await advance(1500);
  expect(mocks.log).toHaveBeenCalledTimes(calls);
  expect(mocks.cancelExecution).not.toHaveBeenCalled();
  view.rerender(<ProjectRunDock {...props} active={false} />);
  const loads = mocks.listExecutions.mock.calls.length;
  await advance(1500);
  expect(mocks.listExecutions).toHaveBeenCalledTimes(loads);
  mocks.listExecutions.mockResolvedValue([run("completed")]);
  view.rerender(<ProjectRunDock {...props} />);
  fireEvent.click(
    screen.getByRole("button", { name: /^(Expand|Collapse) output$/ }),
  );
  await advance();
  await advance(1500);
  const endedLoads = mocks.listExecutions.mock.calls.length;
  const endedLogs = mocks.log.mock.calls.length;
  await advance(2000);
  expect(mocks.listExecutions).toHaveBeenCalledTimes(endedLoads);
  expect(mocks.log).toHaveBeenCalledTimes(endedLogs);
  expect(screen.getByRole("status")).toHaveTextContent("Completed");
});

it("follows an active run with single-run reads and reloads the list once it ends", async () => {
  render(<ProjectRunDock {...props} />);
  await advance();
  expect(mocks.listExecutions).toHaveBeenCalledTimes(1);
  await advance(3000);
  expect(mocks.listExecutions).toHaveBeenCalledTimes(1);
  expect(mocks.executionSummary).toHaveBeenCalledWith("ws", "run");
  mocks.listExecutions.mockResolvedValue([run("completed")]);
  await advance(1000);
  await advance();
  expect(mocks.listExecutions).toHaveBeenCalledTimes(2);
  const summaries = mocks.executionSummary.mock.calls.length;
  await advance(3000);
  expect(mocks.executionSummary).toHaveBeenCalledTimes(summaries);
  expect(screen.getByRole("status")).toHaveTextContent("Completed");
});

it("shows load failures with retry and keeps closing separate from cancellation", async () => {
  mocks.listExecutions.mockRejectedValueOnce(new Error("Disk offline"));
  render(<ProjectRunDock {...props} />);
  await advance();
  expect(screen.getByRole("alert")).toHaveTextContent("Disk offline");
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await advance();
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Stop run" }));
  await advance();
  expect(mocks.cancelExecution).toHaveBeenCalledExactlyOnceWith("run");
  fireEvent.click(screen.getByRole("button", { name: "Close run output" }));
  expect(props.onClose).toHaveBeenCalledOnce();
  expect(mocks.cancelExecution).toHaveBeenCalledTimes(1);
});

it("replaces the selected run without mixing its logs with another run", async () => {
  const view = render(<ProjectRunDock {...props} />);
  await advance();
  mocks.listExecutions.mockResolvedValue([run("completed", "next"), run()]);
  view.rerender(<ProjectRunDock {...props} runId="next" path="second.py" />);
  await advance();
  expect(screen.getByLabelText("Job log")).toHaveTextContent(
    "next stdout line",
  );
  expect(screen.getByLabelText("Job log")).not.toHaveTextContent(
    "run stdout line",
  );
  expect(screen.getByRole("status")).toHaveTextContent("Completed");
});
it("links only a matching source line in a failed traceback", async () => {
  const emit = vi.spyOn(appEvents, "emit");
  mocks.listExecutions.mockResolvedValue([
    {
      ...run("failed"),
      stderr:
        'File "/other/analysis.py", line 14\n  File "/study/analysis.py", line 57, in load',
    },
  ]);
  render(<ProjectRunDock {...props} />);
  await advance();
  fireEvent.click(
    screen.getByRole("button", { name: "Open analysis.py at line 57" }),
  );
  expect(emit).toHaveBeenCalledWith("open-file", {
    workspaceId: "ws",
    location: { path: "analysis.py", line: 57 },
  });
  emit.mockRestore();
});

it("loads a failed receipt's omitted stderr before linking its source", async () => {
  mocks.listExecutions.mockResolvedValue([{ ...run("failed"), stderr: null }]);
  render(<ProjectRunDock {...props} />);
  await advance();
  expect(mocks.executionOutput).toHaveBeenCalledWith("ws", "run");
  expect(
    screen.getByRole("button", { name: "Open analysis.py at line 12" }),
  ).toBeVisible();
  expect(screen.getByText("ValueError: no rows")).toBeVisible();
});

it("names the checks a normally ended run failed instead of an empty error stream", async () => {
  mocks.listExecutions.mockResolvedValue([
    {
      ...run("failed"),
      exitStatus: 0,
      validation: {
        failureReasons: ["The command did not write results/t1.tex."],
      },
    },
  ]);
  render(<ProjectRunDock {...props} />);
  await advance();
  expect(
    screen.getByText("The command did not write results/t1.tex."),
  ).toBeInTheDocument();
  expect(screen.queryByText(/Open Errors and warnings/)).toBeNull();
  mocks.listExecutions.mockResolvedValue([{ ...run("failed"), exitStatus: 1 }]);
  fireEvent.click(screen.getByRole("button", { name: "Refresh run output" }));
  await advance();
  expect(
    screen.getByText("Run failed. Open Errors and warnings for details."),
  ).toBeInTheDocument();
});
