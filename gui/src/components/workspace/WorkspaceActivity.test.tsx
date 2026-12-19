import { act, fireEvent, render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import WorkspaceLiveActivity from "./WorkspaceLiveActivity";
import WorkspaceWorkSummary from "./WorkspaceWorkSummary";
import { createStreamStore } from "../../hooks/workspace/streamStore";
import { observeLiveActivity } from "../../hooks/workspace/liveActivity";
import { workSteps, type TurnWork } from "../../lib/workspaceActivity";
import type { WorkbenchEvent } from "../../lib/workbench/runtimeTypes";

const started = (itemId: string, item: Record<string, unknown>) =>
  ({
    kind: "itemStarted",
    epoch: 1,
    threadId: "thread",
    turnId: "turn",
    itemId,
    itemKind: "toolCall",
    item,
  }) as WorkbenchEvent;

it("thinks until the answer arrives and announces each step only", () => {
  const stream = createStreamStore();
  const page = render(
    <WorkspaceLiveActivity stream={stream} sessionId="s" streaming={false} />,
  );
  expect(screen.getByText("Thinking…")).toBeInTheDocument();
  // The page already says the assistant is working.
  expect(screen.getByRole("status")).toHaveTextContent("");
  act(() =>
    observeLiveActivity(
      stream,
      started("r1", {
        id: "r1",
        tool: "project_read",
        input: '{"path":"analysis/main.do"}',
        status: "inProgress",
      }),
      { record: true, sessionId: "s" },
    ),
  );
  expect(screen.getByRole("status")).toHaveTextContent(
    "Reading analysis/main.do",
  );
  expect(screen.queryByText("Thinking…")).toBeNull();
  // While text streams, the line shows only when a step runs between text.
  page.rerender(
    <WorkspaceLiveActivity stream={stream} sessionId="s" streaming />,
  );
  expect(screen.getAllByText("Reading analysis/main.do")).toHaveLength(2);
  act(() =>
    observeLiveActivity(
      stream,
      {
        kind: "itemCompleted",
        epoch: 1,
        threadId: "thread",
        turnId: "turn",
        itemId: "r1",
      } as WorkbenchEvent,
      { record: true, sessionId: "s" },
    ),
  );
  expect(screen.queryByText("Reading analysis/main.do")).toBeNull();
  expect(screen.queryByText("Thinking…")).toBeNull();
});

it("folds the work into one line and lists the steps when opened", () => {
  const steps = [
    ...workSteps("toolCall", {
      id: "a",
      tool: "project_read",
      input: '{"path":"analysis/main.do"}',
    }),
    ...workSteps("commandExecution", {
      id: "b",
      command: "stata -b do analysis/main.do",
      commandActions: [],
      durationMs: 18_000,
      status: "failed",
    }),
  ];
  const work: TurnWork = {
    turnId: "t",
    steps,
    hidden: 0,
    counts: { read: 1, command: 1, edit: 0, search: 0, page: 0, tool: 0 },
    durationMs: 72_000,
    anchorId: "m",
    after: false,
  };
  const { container } = render(<WorkspaceWorkSummary work={work} />);
  const summary = screen.getByText(
    "Worked for 1m 12s · read 1 file · ran 1 command",
  );
  expect(container.querySelector("details")).not.toHaveAttribute("open");
  expect(screen.queryByText("analysis/main.do")).toBeNull();
  fireEvent.click(summary);
  const details = container.querySelector("details")!;
  details.open = true;
  fireEvent(details, new Event("toggle"));
  expect(screen.getByText("analysis/main.do")).toBeInTheDocument();
  const command = screen.getByText("stata -b do analysis/main.do");
  expect(command.tagName).toBe("CODE");
  expect(screen.getByText("18s")).toBeInTheDocument();
  expect(screen.getByText("failed")).toBeInTheDocument();
});
