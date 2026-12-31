import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import ConversationFromSources from "./ConversationFromSources";

const mocks = vi.hoisted(() => ({
  queue: vi.fn(),
  context: vi.fn(),
  read: vi.fn(),
}));
vi.mock("../../lib/programClient", () => ({
  programClient: { queue: mocks.queue },
}));
vi.mock("../../lib/deskClient", async (original) => ({
  ...(await original<typeof import("../../lib/deskClient")>()),
  deskClient: { context: mocks.context, read: mocks.read },
}));

const source = (id: string) => ({
  object: { workspaceId: "w", kind: "paper", id, revision: 1 },
  role: "source",
});
const onStarted = vi.fn();
const onClose = vi.fn();
const dialog = () =>
  render(
    <ConversationFromSources
      sessionId="session"
      workspaceId="w"
      onStarted={onStarted}
      onClose={onClose}
    />,
  );

beforeEach(() => {
  vi.clearAllMocks();
  mocks.context.mockResolvedValue({
    revision: 1,
    items: [source("a"), source("b")],
  });
  mocks.read.mockImplementation(async (_w: string, object: { id: string }) => ({
    title: `Paper ${object.id}`,
  }));
  mocks.queue.mockResolvedValue({ session: { id: "new" } });
});

it("starts a conversation with the sources that stay chosen", async () => {
  dialog();
  const first = await screen.findByRole("checkbox", { name: "Paper a" });
  expect(first).toBeChecked();
  fireEvent.click(first);
  fireEvent.change(screen.getByRole("textbox", { name: "Title" }), {
    target: { value: " Mechanisms " },
  });
  fireEvent.click(screen.getByRole("button", { name: "Start conversation" }));
  await waitFor(() => expect(onStarted).toHaveBeenCalledWith("new"));
  expect(onClose).toHaveBeenCalled();
  expect(mocks.queue).toHaveBeenCalledExactlyOnceWith("session", {
    action: "branch",
    title: "Mechanisms",
    items: [source("b")],
    operationId: expect.any(String),
  });
});

it("keeps the choices when it could not start", async () => {
  mocks.queue.mockRejectedValue(new Error("The project is locked."));
  dialog();
  await screen.findByRole("checkbox", { name: "Paper a" });
  fireEvent.click(screen.getByRole("button", { name: "Start conversation" }));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn’t start the conversation. The project is locked.",
  );
  expect(onClose).not.toHaveBeenCalled();
  expect(
    screen.getByRole("button", { name: "Start conversation" }),
  ).toBeEnabled();
});

it("needs a source", async () => {
  mocks.context.mockResolvedValue({ revision: 1, items: [] });
  dialog();
  await screen.findByText(/This conversation has no sources yet/);
  expect(
    screen.getByRole("button", { name: "Start conversation" }),
  ).toBeDisabled();
});
