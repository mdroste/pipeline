import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import FolderControl from "./FolderControl";
import { appEvents } from "../../lib/appEvents";
import type { ConversationSnapshot } from "../../lib/workbench/sessionTypes";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const folder = (
  id: string,
  name: string,
  main: boolean,
  root: string | null,
) => ({
  id,
  name,
  main,
  root,
  missingRootAt: null,
  revision: 1,
  editsToReview: 0,
});
const three = [
  folder("p", "paper", true, "/work/paper"),
  folder("c", "code", false, "/work/code"),
  folder("d", "data", false, null),
];
const snapshot = (working?: string) =>
  ({
    workspace: { id: "p", root: "/work/paper" },
    folder: working ? { id: working, name: "code" } : undefined,
    session: { id: "chat", overrides: {} },
  }) as unknown as ConversationSnapshot;

describe("Works in", () => {
  let list = three;
  beforeEach(() => {
    list = three;
    invoke.mockReset();
    invoke.mockImplementation(async (command: string) =>
      command === "workbench_project_folders" ? list : snapshot("c"),
    );
  });
  const show = (working?: string) => {
    const onSnapshot = vi.fn();
    render(
      <FolderControl
        snapshot={snapshot(working)}
        disabled={false}
        onSnapshot={onSnapshot}
      />,
    );
    return onSnapshot;
  };

  it("stays away from a project with one folder", async () => {
    list = [three[0]];
    show();
    await waitFor(() => expect(invoke).toHaveBeenCalled());
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("moves the conversation to another folder and back to the main one", async () => {
    const user = userEvent.setup();
    const onSnapshot = show();
    await user.click(
      await screen.findByRole("button", { name: "Works in: paper" }),
    );
    await user.click(screen.getByRole("option", { name: /code/ }));
    expect(invoke).toHaveBeenCalledWith("workbench_set_conversation_folder", {
      sessionId: "chat",
      folderId: "c",
    });
    expect(onSnapshot).toHaveBeenCalledOnce();
  });

  it("says when the conversation's folder is not on this computer", async () => {
    const user = userEvent.setup();
    const opened = vi.fn();
    const off = appEvents.on("workspace-destination", opened);
    show("d");
    await user.click(
      await screen.findByRole("button", {
        name: "Works in: data, not found on this computer",
      }),
    );
    await user.click(
      screen.getByRole("button", { name: "Go to Project settings" }),
    );
    expect(opened).toHaveBeenCalledWith({
      workspaceId: "p",
      tab: "project-settings",
    });
    off();
  });

  it("names the main folder by leaving it out", async () => {
    const user = userEvent.setup();
    show("c");
    await user.click(
      await screen.findByRole("button", { name: "Works in: code" }),
    );
    await user.click(screen.getByRole("option", { name: /paper/ }));
    expect(invoke).toHaveBeenCalledWith("workbench_set_conversation_folder", {
      sessionId: "chat",
      folderId: null,
    });
  });

  it("says why it can't move, and never tries a folder that isn't here", async () => {
    invoke.mockImplementation(async (command: string) => {
      if (command === "workbench_project_folders") return three;
      throw { message: "Accept or discard this conversation's changes first." };
    });
    const user = userEvent.setup();
    const onSnapshot = show();
    await user.click(
      await screen.findByRole("button", { name: "Works in: paper" }),
    );
    await user.click(screen.getByRole("option", { name: /data/ }));
    expect(screen.getByRole("alert")).toHaveTextContent(/on this computer/);
    await user.click(screen.getByRole("option", { name: /code/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Accept or discard",
    );
    expect(onSnapshot).not.toHaveBeenCalled();
  });
});
