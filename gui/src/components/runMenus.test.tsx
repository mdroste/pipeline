import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import ReviewRunList from "./ReviewRunList";
import ReviewHistoryTrash from "./history-page/ReviewHistoryTrash";
import { queuedRun } from "../test/queuedRunFixture";
import type { TrashedRun } from "../lib/reviewTypes";

const notify = vi.hoisted(() => vi.fn());
vi.mock("./DialogService", () => ({ notify }));

const writeText = vi.fn(async (_text: string) => undefined);
beforeEach(() => {
  vi.clearAllMocks();
  Object.assign(navigator, { clipboard: { writeText } });
});
const items = () =>
  within(screen.getByRole("menu"))
    .getAllByRole("menuitem")
    .map((item) => item.querySelector("span > span")?.textContent);

function list(runs: ReturnType<typeof queuedRun>[]) {
  const handlers = { onOpen: vi.fn(), onCancel: vi.fn(), onDismiss: vi.fn() };
  render(
    <ReviewRunList
      runs={runs}
      limit={2}
      activeRunKey={null}
      unseen={new Set()}
      {...handlers}
    />,
  );
  return handlers;
}

it("gives a running review the rail's actions on right-click", () => {
  const { onCancel, onOpen } = list([queuedRun("draft", "running")]);
  const row = screen.getByRole("button", { name: /^draft\.pdf/ });
  expect(fireEvent.contextMenu(row)).toBe(false);
  expect(items()).toEqual(["Open progress", "Stop review", "Copy input path"]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Stop review" }));
  expect(onCancel).toHaveBeenCalledWith(
    expect.objectContaining({ key: "draft" }),
  );
  fireEvent.contextMenu(row);
  fireEvent.click(screen.getByRole("menuitem", { name: "Open progress" }));
  expect(onOpen).toHaveBeenCalledWith("draft");
});

it("keeps resume and stop available on a paused parse", () => {
  list([queuedRun("draft", "running", { paddlePaused: true })]);
  fireEvent.contextMenu(
    screen.getByRole("button", {
      name: /draft.pdf.*Paused · Reading the document/,
    }),
  );
  expect(items()).toEqual([
    "Open progress",
    "Resume parsing",
    "Stop review",
    "Copy input path",
  ]);
});

it("lets a finished review be dismissed and its review ID copied", async () => {
  const { onDismiss } = list([
    queuedRun("final", "done", { runId: "run_42", finishedAt: 2000 }),
    queuedRun("next", "queued"),
  ]);
  fireEvent.contextMenu(screen.getByRole("button", { name: /^next\.pdf/ }));
  expect(items()).toEqual([
    "Open progress",
    "Remove from queue",
    "Copy input path",
  ]);
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

  fireEvent.contextMenu(screen.getByRole("button", { name: /^final\.pdf/ }));
  expect(items()).toEqual([
    "Open report",
    "Copy input path",
    "Copy review ID",
    "Dismiss from list",
  ]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Copy review ID" }));
  await waitFor(() => expect(writeText).toHaveBeenCalledWith("run_42"));
  fireEvent.contextMenu(screen.getByRole("button", { name: /^final\.pdf/ }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Dismiss from list" }));
  expect(onDismiss).toHaveBeenCalledWith("final");
});

it("restores or deletes a report in Trash from its right-click menu", () => {
  const run: TrashedRun = {
    run_id: "old_run",
    title: "Old draft",
    input_name: "draft.pdf",
    deleted_at: "2026-11-01T12:00:00Z",
  };
  const restore = vi.fn(async () => undefined);
  const remove = vi.fn(async () => undefined);
  render(
    <ReviewHistoryTrash
      runs={[run]}
      loading={false}
      refresh={async () => undefined}
      restore={restore}
      remove={remove}
    />,
  );
  fireEvent.contextMenu(screen.getByText("Old draft"));
  expect(items()).toEqual(["Restore", "Copy review ID", "Delete permanently…"]);
  fireEvent.click(screen.getByRole("menuitem", { name: "Restore" }));
  expect(restore).toHaveBeenCalledWith(run);
  fireEvent.contextMenu(screen.getByText("Old draft"));
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Delete permanently…" }),
  );
  expect(remove).toHaveBeenCalledWith(run);
});
