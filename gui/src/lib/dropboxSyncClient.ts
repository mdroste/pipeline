import { invoke } from "@tauri-apps/api/core";

/**
 * Configure refuses a folder that already holds a library this computer has
 * never synced with, until the researcher says it is theirs.
 */
export const isExistingLibrary = (cause: unknown) =>
  typeof cause === "object" &&
  cause !== null &&
  (cause as { code?: unknown }).code === "sync_existing_library";

export interface SyncConfig {
  folder: string;
  deviceId: string;
  deviceName: string;
  enabled: boolean;
  lastSyncAt: string | null;
}
export interface SyncVersion {
  id: string;
  deviceId: string;
  deviceName: string;
  createdAt: string;
  deleted: boolean;
  preview: string;
}
export interface SyncConflict {
  kind: string;
  entityId: string;
  title: string;
  heads: string[];
  versions: SyncVersion[];
}
export interface SyncDevice {
  deviceId: string;
  deviceName: string;
  createdAt: string;
  versionId: string;
}
/** Another computer in this library, as this one last heard from it. */
export interface SyncComputer {
  deviceId: string;
  deviceName: string;
  syncedAt: string;
  /** Changes it sent that haven't arrived here. */
  arriving: number;
  /** Changes sent from here that it hadn't received when it last synced. */
  outstanding: number;
}
export interface SyncStatus {
  config: SyncConfig | null;
  conflicts: SyncConflict[];
  conflictCount: number;
  devices: SyncDevice[];
  computers?: SyncComputer[];
  /** Records that couldn't sync or are waiting on something from Dropbox. */
  pending: string[];
  /** Routine catching up left for the next passes of a large sync. */
  progress?: string[];
  unpublished: number;
  received: number;
  published: number;
}
/** What one batch of writing sent, and what is left. */
export interface SyncPublished {
  published: number;
  /** Files still to write to the folder. */
  remaining: number;
  unpublished: number;
  computers: SyncComputer[];
  lastSyncAt: string | null;
}
export interface SyncResolution {
  kind: string;
  entityId: string;
  expectedHeads: string[];
  versionId: string | null;
}
export type WorkspaceLayout = Record<string, string>;

export const dropboxSyncClient = {
  status: () => invoke<SyncStatus>("workbench_sync_status"),
  configure: (request: {
    folder: string | null;
    deviceName: string;
    enabled: boolean;
    /** The folder already holds a library and the researcher said it is theirs. */
    joinExisting?: boolean;
  }) => invoke<SyncStatus>("workbench_sync_configure", { request }),
  sync: (layout: WorkspaceLayout, resolution: SyncResolution | null = null) =>
    invoke<SyncStatus>("workbench_sync_now", { layout, resolution }),
  /** Writes the next changes to the folder. Call it until none remain. */
  publish: () => invoke<SyncPublished>("workbench_sync_publish"),
  /** Forgets the library on this computer, keeping its research and the folder. */
  stop: () => invoke<SyncStatus>("workbench_sync_stop"),
  forgetComputer: (deviceId: string) =>
    invoke<SyncStatus>("workbench_sync_forget_computer", { deviceId }),
  version: (versionId: string) =>
    invoke<unknown>("workbench_sync_read_version", { versionId }),
};
