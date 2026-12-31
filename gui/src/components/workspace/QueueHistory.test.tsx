import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import QueueHistory from "./QueueHistory";

const queue = vi.hoisted(() => vi.fn());
vi.mock("../../lib/programClient", () => ({ programClient: { queue } }));

const row = (over: Record<string, unknown> = {}) => ({
  id: "a",
  position: 1,
  revision: 1,
  state: "completed",
  fingerprint: "f",
  result: null,
  request: {
    text: "Test the mechanism",
    model: null,
    effort: null,
    binding: { runtimeRoot: "/project" },
    context: { items: [] },
    turnBudget: 1,
  },
  ...over,
});
const text = (value: string) => ({ ...row().request, text: value });
const onCopyToDraft = vi.fn();
const onRefresh = vi.fn(async () => undefined);
const history = (over: Record<string, unknown> = {}) => (
  <QueueHistory
    sessionId="session"
    workspaceId={null}
    revision={0}
    running={false}
    modelName={(id) => id}
    onCopyToDraft={onCopyToDraft}
    onRefresh={onRefresh}
    {...over}
  />
);

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  queue.mockResolvedValue([]);
});

it("says what became of each message and leaves waiting ones to the message box", async () => {
  queue.mockResolvedValue([
    row({ id: "q", state: "queued", request: text("Waiting") }),
    row({ id: "u", state: "attention", request: text("Unsure") }),
    row({ id: "r", state: "running", request: text("Running") }),
    row({ id: "c", request: text("Done") }),
    row({
      id: "f",
      state: "failed",
      result: { receipt: { state: "failed" } },
      request: text("Failed"),
    }),
    row({
      id: "s",
      state: "failed",
      result: { receipt: { state: "interrupted" } },
      request: text("Stopped"),
    }),
    row({ id: "x", state: "cancelled", request: text("Removed") }),
    row({
      id: "d",
      state: "cancelled",
      result: { notice: "Not confirmed" },
      request: text("Dismissed"),
    }),
  ]);
  render(history());
  await screen.findByText("Done");
  expect(
    screen
      .getAllByRole("listitem")
      .map((item) => item.firstElementChild?.textContent),
  ).toEqual([
    "RunningSent. The answer is on its way.",
    "DoneSent",
    "FailedSent. The answer failed.",
    "StoppedSent. The answer was stopped.",
    "RemovedRemoved from queue",
    "DismissedDismissed without confirmation that it was sent",
  ]);
  expect(screen.queryByRole("button", { name: "Older messages" })).toBeNull();
});

it("pages through older messages", async () => {
  queue.mockImplementation(
    async (_session: string, action: { historyOffset: number }) =>
      action.historyOffset
        ? [row({ request: text("Oldest message") })]
        : Array.from({ length: 100 }, (_, index) =>
            row({ id: `${index}`, request: text(`Message ${index}`) }),
          ),
  );
  render(history());
  await screen.findByText("Message 99");
  expect(screen.getByRole("button", { name: "Newer messages" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Older messages" }));
  await screen.findByText("Oldest message");
  expect(queue).toHaveBeenLastCalledWith("session", {
    action: "list",
    historyOffset: 100,
  });
  expect(screen.getByRole("button", { name: "Older messages" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Newer messages" }));
  await screen.findByText("Message 99");
});

it("reads the list again when the queue changes or an answer ends", async () => {
  const view = render(history({ running: true }));
  await screen.findByText("No messages have left the queue yet.");
  queue.mockResolvedValue([row()]);
  view.rerender(history({ running: true, revision: 1 }));
  await screen.findByText("Test the mechanism");
  view.rerender(history({ revision: 1 }));
  await waitFor(() => expect(queue).toHaveBeenCalledTimes(3));
});

it("offers a status check while the answer is on its way", async () => {
  queue.mockResolvedValue([row({ state: "running" })]);
  render(history());
  fireEvent.contextMenu(await screen.findByText("Test the mechanism"));
  expect(
    screen
      .getAllByRole("menuitem")
      .map((item) => item.querySelector("span > span")?.textContent),
  ).toEqual([
    "Check message status",
    "Copy to message box",
    "Copy message",
    "Details…",
  ]);
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Check message status" }),
  );
  await waitFor(() =>
    expect(queue).toHaveBeenCalledWith("session", {
      action: "reconcile",
      id: "a",
    }),
  );
  await waitFor(() => expect(onRefresh).toHaveBeenCalled());
});

it("shows a failed load with a way to try again", async () => {
  queue.mockRejectedValueOnce(new Error("The store is busy."));
  render(history());
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn’t load the queue history. The store is busy.",
  );
  queue.mockResolvedValue([row()]);
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByText("Test the mechanism");
  expect(screen.queryByRole("alert")).toBeNull();
});

it("gives back a message once written here and never queued", async () => {
  localStorage.setItem("pipeline.nextFollowup.session", "Try another sample");
  render(history());
  expect(await screen.findByText("Try another sample")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Move to message box" }));
  expect(onCopyToDraft).toHaveBeenCalledWith("Try another sample");
  expect(screen.queryByText("Try another sample")).toBeNull();
  expect(localStorage.getItem("pipeline.nextFollowup.session")).toBeNull();
});
