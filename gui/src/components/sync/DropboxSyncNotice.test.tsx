import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { cleanup, render, screen } from "@testing-library/react";
import DropboxSyncNotice from "./DropboxSyncNotice";
import type { SyncStatus } from "../../lib/dropboxSyncClient";

const mocks = vi.hoisted(() => ({
  state: {
    status: null as SyncStatus | null,
    error: "",
    incoming: false,
  },
}));
vi.mock("../../hooks/useDropboxSync", () => ({
  useDropboxSyncBackground: () => mocks.state,
  dismissIncomingSyncNotice: vi.fn(),
}));
vi.mock("../../lib/router", () => ({ router: { navigate: vi.fn() } }));

const status = (overrides: Partial<SyncStatus>): SyncStatus => ({
  config: {
    folder: "/Dropbox/Pipeline Sync",
    deviceId: "here",
    deviceName: "Laptop",
    enabled: true,
    lastSyncAt: null,
  },
  conflicts: [],
  conflictCount: 0,
  devices: [],
  pending: [],
  progress: [],
  unpublished: 0,
  received: 0,
  published: 0,
  ...overrides,
});

beforeEach(() => {
  mocks.state.error = "";
  mocks.state.incoming = false;
});
afterEach(cleanup);

it("stays quiet while a large first sync is only catching up", () => {
  mocks.state.status = status({
    progress: [
      "120 records will sync once their files are copied to Dropbox.",
      "40 more revisions will be read from Dropbox in the next sync.",
    ],
  });
  render(<DropboxSyncNotice />);
  expect(screen.queryByText(/needs attention/)).toBeNull();
});

it("asks for attention when a record couldn't sync", () => {
  mocks.state.status = status({
    pending: ["Figure was not synced: its saved file can't be read"],
  });
  render(<DropboxSyncNotice />);
  expect(screen.getByRole("status")).toHaveTextContent(
    "Dropbox sync needs attention",
  );
});
