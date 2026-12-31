import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import DropboxSyncSettings from "./DropboxSyncSettings";
import type { SyncStatus } from "../../lib/dropboxSyncClient";

const mocks = vi.hoisted(() => ({
  configure: vi.fn(),
  run: vi.fn(),
  refresh: vi.fn(),
  open: vi.fn(),
  version: vi.fn(),
  navigate: vi.fn(),
  confirm: vi.fn(),
  flush: vi.fn(),
  stop: vi.fn(),
  forget: vi.fn(),
  deleteSession: vi.fn(),
  state: {
    status: null as SyncStatus | null,
    busy: false,
    error: "",
    incoming: false,
  },
}));
vi.mock("../../hooks/useDropboxSync", () => ({
  useDropboxSync: () => mocks.state,
  configureDropboxSync: mocks.configure,
  runDropboxSync: mocks.run,
  refreshDropboxSync: mocks.refresh,
  stopDropboxSync: mocks.stop,
  forgetSyncComputer: mocks.forget,
}));
vi.mock("../../lib/workbench/conversationClient", () => ({
  conversationClient: { deleteSession: mocks.deleteSession },
}));
vi.mock("../../lib/dropboxSyncClient", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/dropboxSyncClient")>()),
  dropboxSyncClient: { version: mocks.version },
}));
vi.mock("../../lib/router", () => ({ router: { navigate: mocks.navigate } }));
vi.mock("../../lib/flushDrafts", () => ({ flushDrafts: mocks.flush }));
vi.mock("../DialogService", () => ({
  confirmDialog: mocks.confirm,
  notify: vi.fn(),
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: mocks.open }));

const empty: SyncStatus = {
  config: null,
  conflicts: [],
  conflictCount: 0,
  devices: [],
  pending: [],
  unpublished: 0,
  received: 0,
  published: 0,
};
const enabled = {
  folder: "/Dropbox/Pipeline Sync",
  deviceId: "here",
  deviceName: "Laptop",
  enabled: true,
  lastSyncAt: null,
};

describe("Dropbox sync settings", () => {
  beforeEach(() => {
    vi.clearAllMocks();
    localStorage.clear();
    mocks.state.status = structuredClone(empty);
    mocks.state.busy = false;
    mocks.state.error = "";
    mocks.confirm.mockResolvedValue(true);
    mocks.configure.mockResolvedValue(empty);
    mocks.run.mockResolvedValue(empty);
    mocks.navigate.mockResolvedValue(true);
  });

  it("enables the chosen folder with a device name and performs the first sync", async () => {
    mocks.open.mockResolvedValue("/Dropbox");
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    expect(
      screen.getByText(/Don’t share this folder with a coauthor/),
    ).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Enable Dropbox sync…" }),
    ).toBeDisabled();
    await user.type(
      screen.getByRole("textbox", { name: "This computer’s name" }),
      "Office",
    );
    await user.click(
      screen.getByRole("button", { name: "Enable Dropbox sync…" }),
    );
    expect(mocks.configure).toHaveBeenCalledWith({
      folder: "/Dropbox",
      deviceName: "Office",
      enabled: true,
    });
    expect(mocks.run).toHaveBeenCalledOnce();
  });

  it("asks before joining a folder that already holds a library", async () => {
    mocks.open.mockResolvedValue("/Dropbox");
    const existing = {
      code: "sync_existing_library",
      message: "This folder already holds a Pipeline sync library.",
    };
    mocks.configure.mockRejectedValueOnce(existing);
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.type(screen.getByRole("textbox"), "Office");
    await user.click(
      screen.getByRole("button", { name: "Enable Dropbox sync…" }),
    );
    expect(mocks.confirm).toHaveBeenCalledWith(
      expect.stringContaining("To share a project with a coauthor, use Git"),
      expect.objectContaining({ confirmLabel: "Join my library" }),
    );
    expect(mocks.configure).toHaveBeenLastCalledWith({
      folder: "/Dropbox",
      deviceName: "Office",
      enabled: true,
      joinExisting: true,
    });
    expect(mocks.run).toHaveBeenCalledOnce();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("joins nothing when the researcher says the library isn’t theirs", async () => {
    mocks.open.mockResolvedValue("/Dropbox");
    mocks.configure.mockRejectedValueOnce({ code: "sync_existing_library" });
    mocks.confirm.mockResolvedValue(false);
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.type(screen.getByRole("textbox"), "Office");
    await user.click(
      screen.getByRole("button", { name: "Enable Dropbox sync…" }),
    );
    expect(mocks.configure).toHaveBeenCalledOnce();
    expect(mocks.run).not.toHaveBeenCalled();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("cancelling folder selection does not enable sync", async () => {
    mocks.open.mockResolvedValue(null);
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.type(screen.getByRole("textbox"), "Office");
    await user.click(
      screen.getByRole("button", { name: "Enable Dropbox sync…" }),
    );
    expect(mocks.configure).not.toHaveBeenCalled();
  });

  it("pauses without starting a synchronization pass", async () => {
    mocks.state.status = { ...empty, config: enabled };
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    expect(
      screen.getByText(/Don’t share this folder with a coauthor/),
    ).not.toBeVisible();
    expect(screen.getByRole("status")).toHaveTextContent(
      "Sync is on. Not synced yet.",
    );
    await user.click(screen.getByRole("button", { name: "Pause sync" }));
    expect(mocks.configure).toHaveBeenCalledWith({
      folder: null,
      deviceName: "Laptop",
      enabled: false,
    });
    expect(mocks.run).not.toHaveBeenCalled();
  });

  it("resumes another layout with a recoverable local backup", async () => {
    localStorage.setItem("pipeline.workspace.workspaceId", "before");
    mocks.state.status = {
      ...empty,
      config: enabled,
      devices: [
        {
          deviceId: "other",
          deviceName: "Desktop",
          versionId: "revision",
          createdAt: "2026-12-01",
        },
      ],
    };
    mocks.version.mockResolvedValue({
      "pipeline.workspace.workspaceId": "after",
      "pipeline.workspace.sessionId": "chat",
    });
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.click(
      screen.getByRole("button", {
        name: "Resume where you left off on Desktop",
      }),
    );
    await waitFor(() =>
      expect(mocks.navigate).toHaveBeenCalledWith({
        page: "workspace",
        surface: "project",
        projectId: "after",
        sessionId: "chat",
      }),
    );
    expect(mocks.flush).toHaveBeenCalledOnce();
    expect(localStorage.getItem("pipeline.sync.previousLayout")).toContain(
      "before",
    );
    expect(
      screen.getByRole("button", { name: "Restore previous window layout" }),
    ).toBeVisible();
  });

  it("says how current each other computer is", async () => {
    const computer = {
      deviceName: "Office",
      syncedAt: "2026-12-22T14:20:00",
      arriving: 0,
      outstanding: 0,
    };
    mocks.state.status = {
      ...empty,
      config: enabled,
      computers: [
        { ...computer, deviceId: "office" },
        { ...computer, deviceId: "home", deviceName: "Home", outstanding: 3 },
        { ...computer, deviceId: "lab", deviceName: "Lab", arriving: 1 },
      ],
      devices: ["here", "office", "old"].map((deviceId) => ({
        deviceId,
        deviceName: deviceId === "old" ? "Old laptop" : deviceId,
        versionId: deviceId,
        createdAt: "2026-12-01T09:00:00",
      })),
    };
    render(<DropboxSyncSettings />);
    const list = screen.getByRole("region", { name: "Your other computers" });
    const rows = Array.from(list.children)
      .slice(1)
      .map((row) => row.textContent);
    expect(rows).toEqual([
      "OfficeUp to date as of Dec 22, 2026, 2:20 PM.Resume where you left offForget…",
      "HomeUp to date as of Dec 22, 2026, 2:20 PM. It hasn’t received 3 changes from this computer.Forget…",
      "Lab1 change still arriving. Last synced Dec 22, 2026, 2:20 PM.Forget…",
      "Old laptopLast seen Dec 1, 2026, 9:00 AM.Resume where you left offForget…",
    ]);
    const user = userEvent.setup();
    await user.click(screen.getByRole("button", { name: "Forget Home" }));
    expect(mocks.confirm).toHaveBeenCalledWith(
      expect.stringContaining("no longer sync"),
      expect.objectContaining({ title: "Forget “Home”?" }),
    );
    expect(mocks.forget).toHaveBeenCalledWith("home");
  });

  it("keeps the rarer steps folded under Manage sync", async () => {
    mocks.state.status = { ...empty, config: enabled };
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    const name = screen.getByLabelText("This computer’s name");
    expect(name).not.toBeVisible();
    await user.click(screen.getByText("Manage sync"));
    expect(name).toBeVisible();
    await user.clear(name);
    await user.type(name, "Office");
    await user.click(screen.getByRole("button", { name: "Save name" }));
    expect(mocks.configure).toHaveBeenCalledWith({
      folder: null,
      deviceName: "Office",
      enabled: true,
    });
    await user.click(screen.getByRole("button", { name: "Refresh status" }));
    expect(mocks.refresh).toHaveBeenCalledOnce();
  });

  it("offers Refresh status when the first read of the status fails", async () => {
    mocks.state.status = null;
    mocks.state.error = "The sync folder can’t be read.";
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.click(screen.getByRole("button", { name: "Refresh status" }));
    expect(mocks.refresh).toHaveBeenCalledOnce();
  });

  it("reconnects a moved Dropbox folder and syncs from it", async () => {
    mocks.state.status = { ...empty, config: enabled };
    mocks.open.mockResolvedValue("/New Dropbox");
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.click(screen.getByText("Manage sync"));
    // Reconnecting picks a folder too, so the warning is beside it.
    expect(
      screen.getByText(/Don’t share this folder with a coauthor/),
    ).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Reconnect folder…" }));
    expect(mocks.configure).toHaveBeenCalledWith({
      folder: "/New Dropbox",
      deviceName: "Laptop",
      enabled: true,
    });
    expect(mocks.run).toHaveBeenCalledOnce();
  });

  it("stops syncing on this computer once confirmed", async () => {
    mocks.state.status = { ...empty, config: enabled };
    mocks.confirm.mockResolvedValueOnce(false);
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.click(screen.getByText("Manage sync"));
    const button = screen.getByRole("button", {
      name: "Stop syncing on this computer…",
    });
    await user.click(button);
    expect(mocks.stop).not.toHaveBeenCalled();
    await user.click(button);
    expect(mocks.stop).toHaveBeenCalledOnce();
  });

  it("deletes a conversation here too when it was deleted elsewhere", async () => {
    mocks.state.status = {
      ...empty,
      config: enabled,
      conflictCount: 1,
      conflicts: [
        {
          kind: "sessions",
          entityId: "chat",
          title: "Analysis",
          heads: ["gone"],
          versions: [
            {
              id: "gone",
              deviceId: "other",
              deviceName: "Desktop",
              createdAt: "2026-12-01",
              deleted: true,
              preview: "null",
            },
          ],
        },
      ],
    };
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.click(screen.getByText("Analysis"));
    await user.click(screen.getByRole("button", { name: "Delete here too" }));
    expect(mocks.confirm).toHaveBeenCalledWith(
      expect.stringContaining("Notes and sources stay with their project."),
      expect.objectContaining({ title: "Delete “Analysis”?" }),
    );
    expect(mocks.deleteSession).toHaveBeenCalledWith(
      expect.objectContaining({ sessionId: "chat" }),
    );
    expect(mocks.run).toHaveBeenCalledWith();
  });

  it("leaves the workspace alone if Settings closes while a layout loads", async () => {
    localStorage.setItem("pipeline.workspace.workspaceId", "before");
    mocks.state.status = {
      ...empty,
      config: enabled,
      devices: [
        {
          deviceId: "other",
          deviceName: "Desktop",
          versionId: "revision",
          createdAt: "2026-12-01",
        },
      ],
    };
    let deliver!: (value: unknown) => void;
    mocks.version.mockReturnValue(
      new Promise((resolve) => {
        deliver = resolve;
      }),
    );
    const user = userEvent.setup();
    const { unmount } = render(<DropboxSyncSettings />);
    await user.click(
      screen.getByRole("button", {
        name: "Resume where you left off on Desktop",
      }),
    );
    await waitFor(() => expect(mocks.version).toHaveBeenCalledOnce());
    unmount();
    deliver({ "pipeline.workspace.workspaceId": "after" });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(localStorage.getItem("pipeline.workspace.workspaceId")).toBe(
      "before",
    );
    expect(mocks.navigate).not.toHaveBeenCalled();
  });

  it("sends the reviewed heads and selected version when resolving a conflict", async () => {
    mocks.state.status = {
      ...empty,
      config: enabled,
      conflictCount: 1,
      conflicts: [
        {
          kind: "sessions",
          entityId: "chat",
          title: "Analysis",
          heads: ["one", "two"],
          versions: [
            {
              id: "two",
              deviceId: "other",
              deviceName: "Desktop",
              createdAt: "2026-12-01",
              deleted: false,
              preview: '{"title":"Incoming"}',
            },
          ],
        },
      ],
    };
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.click(screen.getByText("Analysis"));
    expect(
      screen.queryByRole("button", { name: "Delete here too" }),
    ).toBeNull();
    await user.click(screen.getByRole("button", { name: "Use theirs" }));
    expect(mocks.run).toHaveBeenCalledWith({
      kind: "sessions",
      entityId: "chat",
      expectedHeads: ["one", "two"],
      versionId: "two",
    });
  });

  it("shows a version as named fields and copies its full record", async () => {
    const record = {
      id: "note",
      workspace_id: "ws",
      title: "Pretrends",
      body_json: { text: "Check the placebo window.", claimId: "c1" },
      updated_at: "2026-12-01T09:00:00Z",
      summary: "x".repeat(2_000),
    };
    const full = JSON.stringify(record, null, 2);
    mocks.version.mockResolvedValue(record);
    mocks.state.status = {
      ...empty,
      config: enabled,
      conflictCount: 1,
      conflicts: [
        {
          kind: "notes",
          entityId: "note",
          title: "Pretrends",
          heads: ["mine", "theirs"],
          versions: [
            {
              id: "theirs",
              deviceId: "other",
              deviceName: "Desktop",
              createdAt: "2026-12-01",
              deleted: false,
              preview: full.slice(0, 2_000),
            },
            {
              id: "mine",
              deviceId: "here",
              deviceName: "Laptop",
              createdAt: "2026-12-01",
              deleted: false,
              preview: '{\n  "title": "Pre-trends"\n}',
            },
          ],
        },
      ],
    };
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.click(screen.getByText("Pretrends", { selector: "summary *" }));
    // The cut record still gives its fields, without the stored names.
    expect(
      screen.getByRole("row", { name: /^Text Check the placebo window\./ }),
    ).toBeVisible();
    expect(screen.queryByText(/workspace_id|body_json/)).toBeNull();
    // This computer’s own version is not "theirs".
    expect(screen.getByText("Laptop (this computer)")).toBeVisible();
    expect(
      screen.getByRole("button", { name: "Use this version" }),
    ).toBeVisible();
    expect(screen.getAllByRole("button", { name: "Use theirs" })).toHaveLength(
      1,
    );
    await user.click(screen.getByRole("button", { name: "Open full record" }));
    expect(mocks.version).toHaveBeenCalledWith("theirs");
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "Open full record" }),
      ).toBeNull(),
    );
    await user.click(
      screen.getAllByRole("button", { name: "Copy details" })[0],
    );
    expect(await navigator.clipboard.readText()).toBe(full);
  });

  it("says when a version’s preview is cut off before anything readable", async () => {
    const record = { body_json: { text: "x".repeat(3_000) }, id: "task" };
    mocks.version.mockResolvedValue(record);
    mocks.state.status = {
      ...empty,
      config: enabled,
      conflictCount: 1,
      conflicts: [
        {
          kind: "project_records",
          entityId: "task",
          title: "Robustness checks",
          heads: ["mine", "theirs"],
          versions: [
            {
              id: "theirs",
              deviceId: "other",
              deviceName: "Desktop",
              createdAt: "2026-12-01",
              deleted: false,
              preview: JSON.stringify(record, null, 2).slice(0, 2_000),
            },
          ],
        },
      ],
    };
    const user = userEvent.setup();
    render(<DropboxSyncSettings />);
    await user.click(screen.getByText("Robustness checks"));
    expect(screen.getByText(/^The preview is cut off\./)).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Open full record" }));
    expect(await screen.findByRole("row", { name: /^Text x+/ })).toBeVisible();
    expect(screen.queryByText(/The preview is cut off/)).toBeNull();
  });

  it("shows routine catching up apart from records that need attention", () => {
    mocks.state.status = {
      ...structuredClone(empty),
      config: enabled,
      progress: ["3 records will sync once their files are copied to Dropbox."],
    };
    render(<DropboxSyncSettings />);
    expect(screen.getByText(/Sync is still catching up/)).toBeInTheDocument();
    expect(
      screen.getByText(
        "3 records will sync once their files are copied to Dropbox.",
      ),
    ).toBeInTheDocument();
    expect(screen.queryByText(/Some records are waiting/)).toBeNull();
  });
});
