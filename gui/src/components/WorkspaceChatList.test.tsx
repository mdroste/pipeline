import { render, screen, fireEvent, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import ChatList from "./WorkspaceChatList";
import type { WorkbenchSession } from "../lib/workbench/sessionTypes";
const index = vi.hoisted(() => vi.fn());
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: { index },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
}));
beforeEach(() => {
  vi.clearAllMocks();
  index.mockResolvedValue({ items: [], nextCursor: null });
});
it("searches an older conversation in its project and respects archived scope", async () => {
  const open = vi.fn();
  index.mockImplementation(async (archived, _unfiled, query) => ({
    items:
      query === "older"
        ? [
            {
              session: {
                id: "old",
                title: "Older matching conversation",
                workspaceId: "p",
                archivedAt: archived ? "now" : null,
              },
              projectName: "Project",
            },
          ]
        : [],
    nextCursor: null,
  }));
  const props = {
    sessions: [
      { id: "new", title: "Newest", workspaceId: "p" },
    ] as WorkbenchSession[],
    workspaceId: "p",
    onSelectSession: open,
    onArchived: vi.fn(),
    hasOlderSessions: true,
    onLoadOlderSessions: vi.fn(),
  };
  const page = render(<ChatList {...props} />);
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "older" },
  });
  expect(screen.queryByText("No matching conversations.")).toBeNull();
  fireEvent.click(
    await screen.findByRole("button", { name: /Older matching/ }),
  );
  expect(open).toHaveBeenCalledWith("old");
  expect(index).toHaveBeenLastCalledWith(
    false,
    false,
    "older",
    false,
    null,
    "p",
  );
  expect(props.onLoadOlderSessions).not.toHaveBeenCalled();
  page.rerender(<ChatList {...props} showArchived />);
  await waitFor(() =>
    expect(index).toHaveBeenLastCalledWith(
      true,
      false,
      "older",
      false,
      null,
      "p",
    ),
  );
});
it("retains loaded row actions and offers retry when indexed search fails", async () => {
  const restore = vi.fn();
  const props = {
    sessions: [
      {
        id: "old",
        title: "Older chat",
        workspaceId: "p",
        archivedAt: "now",
        revision: 1,
      },
    ] as WorkbenchSession[],
    workspaceId: "p",
    showArchived: true,
    onSelectSession: vi.fn(),
    conversationActions: () => ({
      onArchive: restore,
      onRename: vi.fn(),
      onMove: vi.fn(),
      onGenerateTitle: vi.fn(),
      onDelete: vi.fn(),
    }),
  };
  render(<ChatList {...props} />);
  fireEvent.click(
    screen.getByRole("button", { name: "Conversation actions for Older chat" }),
  );
  fireEvent.click(screen.getByRole("menuitem", { name: "Restore" }));
  expect(restore).toHaveBeenCalledOnce();
  index.mockRejectedValueOnce(new Error("Offline"));
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "older" },
  });
  expect(await screen.findByRole("alert")).toHaveTextContent("Offline");
  fireEvent.click(screen.getByRole("button", { name: "Retry" }));
  await screen.findByText("No matching conversations.");
});
