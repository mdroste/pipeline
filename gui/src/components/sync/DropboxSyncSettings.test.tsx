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
}));
vi.mock("../../lib/dropboxSyncClient", () => ({
  dropboxSyncClient: { version: mocks.version },
}));
vi.mock("../../lib/router", () => ({ router: { navigate: mocks.navigate } }));
vi.mock("../../lib/flushDrafts", () => ({ flushDrafts: mocks.flush }));
vi.mock("../DialogService", () => ({ confirmDialog: mocks.confirm }));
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
    mocks.confirm.mockResolvedValue(true);
    mocks.configure.mockResolvedValue(empty);
    mocks.run.mockResolvedValue(empty);
    mocks.navigate.mockResolvedValue(true);
  });

  it("enables the chosen folder with a device name and performs the first sync", async () => {
    mocks.open.mockResolvedValue("/Dropbox");
    const user = userEvent.setup();
    render(<DropboxSyncSettings onSavingChange={() => {}} />);
    expect(
      screen.getByRole("button", { name: "Enable Dropbox sync…" }),
    ).toBeDisabled();
    await user.type(
      screen.getByRole("textbox", { name: "This computer's name" }),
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

  it("cancelling folder selection does not enable sync", async () => {
    mocks.open.mockResolvedValue(null);
    const user = userEvent.setup();
    render(<DropboxSyncSettings onSavingChange={() => {}} />);
    await user.type(screen.getByRole("textbox"), "Office");
    await user.click(
      screen.getByRole("button", { name: "Enable Dropbox sync…" }),
    );
    expect(mocks.configure).not.toHaveBeenCalled();
  });

  it("pauses without starting a synchronization pass", async () => {
    mocks.state.status = { ...empty, config: enabled };
    const user = userEvent.setup();
    render(<DropboxSyncSettings onSavingChange={() => {}} />);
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
    render(<DropboxSyncSettings onSavingChange={() => {}} />);
    await user.click(screen.getByRole("button", { name: "Resume workspace" }));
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
      screen.getByRole("button", { name: "Undo workspace resume" }),
    ).toBeVisible();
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
    render(<DropboxSyncSettings onSavingChange={() => {}} />);
    await user.click(screen.getByText("Analysis"));
    await user.click(
      screen.getByRole("button", { name: "Use version from Desktop" }),
    );
    expect(mocks.run).toHaveBeenCalledWith({
      kind: "sessions",
      entityId: "chat",
      expectedHeads: ["one", "two"],
      versionId: "two",
    });
  });
});
