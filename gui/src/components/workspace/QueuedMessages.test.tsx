// The rows above the message box: what each offers, and what its dialogs show.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import useQueuedMessages from "../../hooks/workspace/useQueuedMessages";
import QueuedMessages from "./QueuedMessages";

const mocks = vi.hoisted(() => ({
  queue: vi.fn(),
  read: vi.fn(),
  copied: vi.fn(),
}));
vi.mock("../../lib/programClient", () => ({
  programClient: { queue: mocks.queue },
}));
vi.mock("../../lib/deskClient", async (original) => ({
  ...(await original<typeof import("../../lib/deskClient")>()),
  deskClient: { read: mocks.read },
}));
vi.mock("../../lib/clipboard", async (original) => ({
  ...(await original<typeof import("../../lib/clipboard")>()),
  copyText: mocks.copied,
}));

const source = (id: string, role = "source") => ({
  object: { workspaceId: "w", kind: "paper", id, revision: 1 },
  role,
});
const row = (over: Record<string, unknown> = {}) => ({
  id: "first",
  position: 1,
  revision: 3,
  state: "queued",
  fingerprint: "saved",
  result: null,
  submissionId: "followup-first",
  automatic: false,
  held: false,
  request: {
    text: "Check the robustness table",
    model: "saved-model",
    effort: "high",
    binding: { runtimeRoot: "/project", permissionProfile: "read-only" },
    context: { items: [source("old")] },
    turnBudget: 1,
  },
  ...over,
});
let rows: ReturnType<typeof row>[];
const onEdit = vi.fn();
const onCopyToDraft = vi.fn();
const onRefresh = vi.fn(async () => undefined);
const onError = vi.fn();

function Queue({ busy = false }: { busy?: boolean }) {
  const queue = useQueuedMessages({
    sessionId: "session",
    busy,
    turns: [],
    items: [],
    options: { model: "", effort: "", onRefresh, onError },
  });
  return (
    <QueuedMessages
      queue={queue}
      name="ChatGPT"
      busy={busy}
      workspaceId="w"
      modelName={(id) => `Model ${id}`}
      onEdit={onEdit}
      onCopyToDraft={onCopyToDraft}
    />
  );
}

beforeEach(() => {
  vi.clearAllMocks();
  rows = [row()];
  mocks.queue.mockImplementation(async () => rows);
  mocks.read.mockImplementation(async (_w: string, object: { id: string }) => ({
    title: `Paper ${object.id}`,
  }));
});

const menuItems = () =>
  screen
    .getAllByRole("menuitem")
    .map((item) => item.querySelector("span > span")?.textContent);
const choose = (name: string) =>
  fireEvent.click(screen.getByRole("menuitem", { name }));
const openMore = async (index = 0) =>
  fireEvent.click(
    (await screen.findAllByRole("button", { name: "More actions" }))[index],
  );
const actions = () =>
  mocks.queue.mock.calls
    .map(([, action]) => action)
    .filter((action) => action.action !== "list");

it("offers the row’s buttons and its menu on right-click", async () => {
  rows = [row(), row({ id: "second", revision: 5 })];
  render(<Queue />);
  const [, text] = await screen.findAllByText("Check the robustness table");
  fireEvent.contextMenu(text);
  expect(menuItems()).toEqual([
    "Send now",
    "Edit",
    "Remove",
    "Review sources before sending…",
    "Move up",
    "Move down",
    "Copy to message box",
    "Copy message",
    "Details…",
  ]);
  expect(screen.getByRole("menuitem", { name: "Move down" })).toBeDisabled();
  choose("Move up");
  await waitFor(() =>
    expect(actions()).toEqual([
      { action: "control", id: "second", revision: 5, control: "up" },
    ]),
  );
});

it("keeps Move up and Move down out of the menu of a lone message", async () => {
  render(<Queue />);
  await openMore();
  expect(menuItems()).toEqual([
    "Review sources before sending…",
    "Copy to message box",
    "Copy message",
    "Details…",
  ]);
  choose("Copy to message box");
  expect(onCopyToDraft).toHaveBeenCalledWith(rows[0]);
  await openMore();
  choose("Copy message");
  expect(mocks.copied).toHaveBeenCalledWith(
    "Check the robustness table",
    "message",
  );
  expect(actions()).toEqual([]);
});

it("sends the fingerprint on screen once despite a double click", async () => {
  let finish: () => void = () => undefined;
  const sending = new Promise<void>((resolve) => {
    finish = resolve;
  });
  mocks.queue.mockImplementation(
    async (_session: string, action: { action: string }) => {
      if (action.action !== "run") return rows;
      await sending;
      return [];
    },
  );
  render(<Queue />);
  const send = await screen.findByRole("button", { name: "Send now" });
  fireEvent.click(send);
  fireEvent.click(send);
  finish();
  await waitFor(() => expect(onRefresh).toHaveBeenCalled());
  expect(actions()).toEqual([
    { action: "run", id: "first", fingerprint: "saved" },
  ]);
});

it("reads the queue again when a send is refused", async () => {
  mocks.queue.mockImplementation(
    async (_session: string, action: { action: string }) => {
      if (action.action !== "run") return rows;
      rows = [row({ revision: 4, fingerprint: "requeued" })];
      throw new Error("The follow-up was not sent and is back in the queue.");
    },
  );
  render(<Queue />);
  fireEvent.click(await screen.findByRole("button", { name: "Send now" }));
  await waitFor(() =>
    expect(onError).toHaveBeenCalledWith(
      expect.stringContaining("back in the queue"),
    ),
  );
  await waitFor(() =>
    expect(screen.getByRole("button", { name: "Send now" })).toBeEnabled(),
  );
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() =>
    expect(actions()).toContainEqual({
      action: "run",
      id: "first",
      fingerprint: "requeued",
    }),
  );
});

it("offers Dismiss and a status check only for an unconfirmed message", async () => {
  rows = [row({ id: "unsure", state: "attention" }), row({ id: "waiting" })];
  render(<Queue />);
  expect(
    await screen.findAllByRole("button", { name: "Dismiss" }),
  ).toHaveLength(1);
  expect(screen.getAllByRole("button", { name: "Remove" })).toHaveLength(1);
  await openMore(1);
  expect(
    screen.queryByRole("menuitem", { name: "Check message status" }),
  ).toBeNull();
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
  await openMore(0);
  choose("Check message status");
  await waitFor(() =>
    expect(actions()).toEqual([{ action: "reconcile", id: "unsure" }]),
  );
  await waitFor(() => expect(onRefresh).toHaveBeenCalled());
});

it("reviews and updates a message without sending it", async () => {
  mocks.queue.mockImplementation(
    async (_session: string, action: { action: string }) => {
      if (action.action === "reviewContext")
        return {
          id: "first",
          revision: 3,
          request: {
            ...row().request,
            context: { items: [source("new", "main")] },
          },
          previousContext: { items: [source("old")] },
          previousRoot: "/project",
          conversationTitle: "Research",
          workspaceName: "Paper",
          conversationChanged: true,
          settingsChanged: true,
          modelReset: false,
          previousModel: null,
          settings: {
            preset: "Research",
            permissions: "edit-network",
            commandNetwork: true,
            modules: ["paper_tools"],
            instructions: "",
          },
          fingerprint: "review-token",
        };
      if (action.action === "refreshContext")
        rows = [row({ revision: 4, fingerprint: "fresh" })];
      return rows;
    },
  );
  render(<Queue />);
  await openMore();
  choose("Review sources before sending…");
  const dialog = await screen.findByRole("dialog", {
    name: "Review sources before sending",
  });
  for (const change of [
    "The conversation has newer messages.",
    "The sources are different.",
    "What commands may do is different.",
  ])
    expect(screen.getByText(change)).toBeVisible();
  expect(await screen.findByText("Paper old")).toBeVisible();
  expect(dialog).toHaveTextContent("Paper new · Main paper");
  expect(dialog).toHaveTextContent("Model saved-model");
  expect(dialog).toHaveTextContent("Can change files · internet access");
  expect(dialog).not.toHaveTextContent("paper_tools");
  fireEvent.click(screen.getByRole("button", { name: "Update message" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  expect(actions()).toEqual([
    { action: "reviewContext", id: "first", revision: 3 },
    {
      action: "refreshContext",
      id: "first",
      revision: 3,
      fingerprint: "review-token",
    },
  ]);
  fireEvent.click(screen.getByRole("button", { name: "Send now" }));
  await waitFor(() =>
    expect(actions()).toContainEqual({
      action: "run",
      id: "first",
      fingerprint: "fresh",
    }),
  );
});

it("waits for the answer before a review", async () => {
  render(<Queue busy />);
  await openMore();
  expect(
    screen.getByRole("menuitem", { name: "Review sources before sending…" }),
  ).toBeDisabled();
});

it("shows what is saved with a message", async () => {
  render(<Queue />);
  await openMore();
  choose("Details…");
  const dialog = await screen.findByRole("dialog", { name: "Queued message" });
  expect(await screen.findByText("Paper old")).toBeVisible();
  expect(dialog).toHaveTextContent("Model saved-model");
  expect(dialog).toHaveTextContent("/project");
  fireEvent.click(screen.getByRole("button", { name: "Copy details" }));
  expect(mocks.copied).toHaveBeenCalledWith(
    JSON.stringify(rows[0], null, 2),
    "details",
  );
});
