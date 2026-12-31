import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import type { Chain, Receipt, TaskRun } from "../../lib/taskTypes";
import Recovery from "./Recovery";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const steps: Chain["steps"] = [
  { id: "wait", label: "Wait", kind: "delay", seconds: 60 },
  { id: "ask", label: "Ask", kind: "workspace", prompt: "Read" },
  { id: "again", label: "Again", kind: "workspace", prompt: "Write" },
];
/** A run that finished the named steps, with a limit of two. */
const run = (...finished: string[]) =>
  ({
    state: "attention",
    deadlineAt: 9999999999,
    chain: {
      steps,
      limits: { maxActions: 2, actionTimeoutSecs: 60, deadlineHours: 2 },
    },
    scope: { sessionId: null, workspaceId: null },
    progress: {
      actions: finished.length,
      receipts: Object.fromEntries(
        finished.map((stepId) => [
          stepId,
          { stepId, address: stepId, state: "completed" } as Receipt,
        ]),
      ),
    },
  }) as unknown as TaskRun;

it.each([
  ["only waited for one of its two steps", ["wait", "ask"], false],
  ["used both", ["wait", "ask", "again"], true],
])("offers more steps to a run that %s", (_, finished, offered) => {
  render(
    <Recovery
      run={run(...finished)}
      busy={false}
      correctedPapers={{}}
      onCorrectedPapers={vi.fn()}
      onControl={vi.fn()}
    />,
  );
  fireEvent.click(
    screen.getByRole("button", { name: "More recovery options" }),
  );
  const retry = screen.getByRole<HTMLButtonElement>("menuitem", {
    name: "Retry unfinished steps…",
  });
  expect(retry.disabled).toBe(!offered);
});

it("tells interrupted steps from failed ones, and acts only when asked", () => {
  const stopped = run("ask", "again");
  stopped.progress.receipts.ask.state = "unknown";
  stopped.progress.receipts.again.state = "failed";
  const control = vi.fn();
  render(
    <Recovery
      run={stopped}
      busy={false}
      correctedPapers={{}}
      onCorrectedPapers={vi.fn()}
      onControl={control}
    />,
  );
  expect(
    screen.getByText(/A step was interrupted\..* Another step failed\./),
  ).toBeInTheDocument();
  fireEvent.click(
    screen.getByRole("button", { name: "More recovery options" }),
  );
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Retry unfinished steps…" }),
  );
  expect(
    screen.getByText(/Retrying may repeat a file change or request\./),
  ).toBeInTheDocument();
  expect(control).not.toHaveBeenCalled();
  fireEvent.click(
    screen.getByRole("button", { name: "Retry unfinished steps" }),
  );
  expect(control).toHaveBeenCalledWith("retry");
});
