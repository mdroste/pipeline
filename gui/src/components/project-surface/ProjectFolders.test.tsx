import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ProjectFolders from "./ProjectFolders";
import { FolderBar } from "./FolderScope";
import { appEvents } from "../../lib/appEvents";
import { attentionRows } from "../../lib/project-overview/arrange";
import { projectMapStamp } from "../../lib/project-overview/stamp";
import type { ProjectFolder } from "../../lib/projectFolders";
import type { SurfaceApi } from "./shared";

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(),
  open: vi.fn(),
  confirm: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mocks.open }));
vi.mock("../DialogService", () => ({ confirmDialog: mocks.confirm }));

const folder = (patch: Partial<ProjectFolder>): ProjectFolder => ({
  id: "p",
  name: "paper",
  main: true,
  root: "/work/paper",
  missingRootAt: null,
  revision: 1,
  editsToReview: 0,
  ...patch,
});
const code = folder({
  id: "c",
  name: "code",
  main: false,
  root: "/work/code",
  revision: 4,
  editsToReview: 2,
  nextEdit: "edit-9",
});
const data = folder({ id: "d", name: "data", main: false, root: null });
const folders = [folder({}), code, data];
const api = { workspaceId: "p" } as SurfaceApi;
const foldersCard = (
  <ProjectFolders api={api} folders={folders} folderSettings={() => null} />
);

describe("a project's folders", () => {
  beforeEach(() => {
    vi.resetAllMocks();
    mocks.invoke.mockResolvedValue({ id: "new" });
  });
  const row = (name: string) =>
    screen
      .getAllByRole("listitem")
      .find((item) => item.textContent?.startsWith(name))!;

  it("adds a folder, reads its files, and tells the open views", async () => {
    mocks.open.mockResolvedValue("/work/extra");
    const changed = vi.fn();
    const off = appEvents.on("project-folders-changed", changed);
    render(foldersCard);
    await userEvent.click(screen.getByRole("button", { name: "Add folder…" }));
    await waitFor(() =>
      expect(changed).toHaveBeenCalledWith({ workspaceId: "p" }),
    );
    off();
    const [added, read] = mocks.invoke.mock.calls;
    expect(added[0]).toBe("workbench_add_project_folder");
    expect(added[1].request).toMatchObject({
      workspaceId: "p",
      root: "/work/extra",
    });
    expect(read[1].request).toMatchObject({
      workspaceId: "new",
      action: "refresh",
    });
  });

  it("shows why a folder can't be added", async () => {
    mocks.open.mockResolvedValue("/work/other");
    mocks.invoke.mockRejectedValue({
      message: "The project “Other” already uses this folder.",
    });
    render(foldersCard);
    await userEvent.click(screen.getByRole("button", { name: "Add folder…" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("“Other”");
  });

  it("asks before removing one, and offers nothing of the kind for the main folder", async () => {
    render(foldersCard);
    expect(within(row("paper")).queryByRole("button")).toBeNull();
    const user = userEvent.setup();
    const remove = async () => {
      await user.click(
        within(row("code")).getByRole("button", { name: "Actions for code" }),
      );
      await user.click(
        screen.getByRole("menuitem", { name: "Remove from project…" }),
      );
    };
    mocks.confirm.mockResolvedValue(false);
    await remove();
    expect(mocks.invoke).not.toHaveBeenCalled();
    mocks.confirm.mockResolvedValue(true);
    await remove();
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "workbench_remove_project_folder",
        { request: expect.objectContaining({ folderId: "c" }) },
      ),
    );
  });

  it("sets up a folder that came from another computer", async () => {
    mocks.open.mockResolvedValue("/here/data");
    render(foldersCard);
    await userEvent.click(
      within(row("data")).getByRole("button", { name: "Choose folder…" }),
    );
    await waitFor(() =>
      expect(mocks.invoke).toHaveBeenCalledWith(
        "workbench_register_workspace_root",
        {
          request: expect.objectContaining({
            workspaceId: "d",
            root: "/here/data",
          }),
        },
      ),
    );
  });

  it("offers a switcher only when there is a choice, and says where edits wait", async () => {
    const onChange = vi.fn();
    const { rerender, container } = render(
      <FolderBar folders={[folders[0]]} current={null} onChange={onChange} />,
    );
    expect(container).toBeEmptyDOMElement();
    rerender(
      <FolderBar folders={folders} current={null} edits onChange={onChange} />,
    );
    await userEvent.click(screen.getByRole("combobox", { name: /Folder/ }));
    const choice = screen.getByRole("option", { name: /code/ });
    expect(choice).toHaveTextContent("2 to review");
    await userEvent.click(choice);
    expect(onChange).toHaveBeenCalledWith("c");
  });

  it("puts edits in other folders on the Overview and rereads the map when their files change", () => {
    const home = {
      changes: [],
      notes: [],
      tasks: [],
      settings: { body: {} },
    } as never;
    const [waiting, ...rest] = attentionRows(home, [], folders);
    expect(rest).toEqual([]);
    expect(waiting).toMatchObject({
      text: "2 edits to review in code",
      action: { tab: "edits", targetId: "edit-9" },
    });
    const stamp = (filesStamp: string) =>
      projectMapStamp(home, [folders[0], { ...code, filesStamp }]);
    expect(stamp("a")).toBe(stamp("a"));
    expect(stamp("a")).not.toBe(stamp("b"));
  });
});
