import { act, fireEvent, render, screen } from "@testing-library/react";
import { useState } from "react";
import { beforeEach, expect, it, vi } from "vitest";
import WorkspaceComposerToolbar from "./WorkspaceComposerToolbar";
import { defaultApprovalMode } from "./conversationAccess";
import { appEvents } from "../../lib/appEvents";
import { mergeSessionSnapshot } from "../../lib/workspaceSessionState";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";

const mocks = vi.hoisted(() => ({ sessionSnapshot: vi.fn() }));
vi.mock("../../lib/workbench/conversationClient", () => ({
  conversationClient: { sessionSnapshot: mocks.sessionSnapshot },
}));

const snapshot = {
  workspace: null,
  session: { id: "s", revision: 1, overrides: {}, draft: "" },
  inheritedMode: "inspect",
  sequence: 1,
  activeBinding: null,
  turns: [],
  items: [],
} as unknown as ConversationSnapshot;

function Toolbar() {
  const [current, setCurrent] = useState<ConversationSnapshot | null>(snapshot);
  return (
    <WorkspaceComposerToolbar
      models={[]}
      model=""
      effort=""
      disabled={false}
      runtime="claude"
      snapshot={current}
      onSnapshot={(next) =>
        setCurrent((old) => mergeSessionSnapshot(old, next))
      }
      setRuntime={vi.fn()}
      setModel={vi.fn()}
      setEffort={vi.fn()}
      saveSelection={vi.fn()}
    />
  );
}

beforeEach(() => {
  mocks.sessionSnapshot.mockReset();
  mocks.sessionSnapshot.mockResolvedValue({
    ...snapshot,
    inheritedMode: "edit",
  });
});

it("shows the approval mode the backend applies when none is saved", () => {
  // workbench/chat_approval.rs: ChatGPT falls back to Ask, every other
  // connection to Sandbox. A mismatch would show "Ask" while commands run unprompted.
  expect(defaultApprovalMode("claude")).toBe("sandbox");
  expect(defaultApprovalMode("claude-code-api")).toBe("sandbox");
  expect(defaultApprovalMode("local")).toBe("sandbox");
  expect(defaultApprovalMode("codex")).toBe("ask");
});

it("names inherited access at once and follows a change to the project's", async () => {
  render(<Toolbar />);
  // Correct on first paint, without reading any settings.
  expect(
    screen.getByRole("button", { name: "Access: Read only" }),
  ).toBeVisible();
  expect(mocks.sessionSnapshot).not.toHaveBeenCalled();
  act(() => appEvents.emit("assistant-settings-changed", { workspaceId: "p" }));
  expect(
    await screen.findByRole("button", { name: "Access: Work freely" }),
  ).toBeVisible();
  expect(mocks.sessionSnapshot).toHaveBeenCalledExactlyOnceWith("s");
});

it("reads access again as its menu opens, and keeps the label if that fails", async () => {
  mocks.sessionSnapshot.mockRejectedValue(new Error("busy"));
  render(<Toolbar />);
  const chip = screen.getByRole("button", { name: "Access: Read only" });
  await act(async () => fireEvent.click(chip));
  expect(mocks.sessionSnapshot).toHaveBeenCalledOnce();
  expect(chip).toHaveAccessibleName("Access: Read only");
});
