// Fake IPC data for app-full.html?dropboxSync=1. Never touches native storage.
import type { SyncResolution, SyncStatus } from "../src/lib/dropboxSyncClient";

export function dropboxSyncFixture(active: boolean) {
  const status: SyncStatus = {
    config: active
      ? {
          folder: "C:\\Users\\Researcher\\Dropbox\\Pipeline Sync",
          deviceId: "laptop",
          deviceName: "Research laptop",
          enabled: true,
          lastSyncAt: "2026-12-01T20:00:00Z",
        }
      : null,
    conflictCount: active ? 1 : 0,
    conflicts: active
      ? [
          {
            kind: "sessions",
            entityId: "ses-referee",
            title: "Identification and robustness checks",
            heads: ["local", "remote"],
            versions: [
              {
                id: "local",
                deviceId: "laptop",
                deviceName: "Research laptop",
                createdAt: "2026-12-01T19:00:00Z",
                deleted: false,
                preview:
                  '{"title":"Identification and robustness checks","draft":"Check the event study specification."}',
              },
              {
                id: "remote",
                deviceId: "desktop",
                deviceName: "Office desktop",
                createdAt: "2026-12-01T19:10:00Z",
                deleted: false,
                preview:
                  '{"title":"Identification and robustness checks","draft":"Compare clustered standard errors."}',
              },
            ],
          },
        ]
      : [],
    devices: active
      ? [
          {
            deviceId: "desktop",
            deviceName: "Office desktop",
            createdAt: "2026-12-01T19:10:00Z",
            versionId: "layout",
          },
        ]
      : [],
    computers: active
      ? [
          {
            deviceId: "desktop",
            deviceName: "Office desktop",
            syncedAt: "2026-12-01T19:58:00Z",
            arriving: 0,
            outstanding: 2,
          },
          {
            deviceId: "home",
            deviceName: "Home iMac",
            syncedAt: "2026-11-30T23:12:00Z",
            arriving: 4,
            outstanding: 0,
          },
        ]
      : [],
    pending: [],
    unpublished: 0,
    received: 0,
    published: 0,
  };
  return {
    workbench_sync_status: () => status,
    workbench_sync_configure: ({
      request,
    }: {
      request: { deviceName: string; enabled: boolean };
    }) => {
      if (status.config) Object.assign(status.config, request);
      return status;
    },
    workbench_sync_now: ({ resolution }: { resolution?: SyncResolution }) => {
      if (resolution) {
        status.conflicts = [];
        status.conflictCount = 0;
      }
      return status;
    },
    workbench_sync_publish: () => ({
      published: 0,
      remaining: 0,
      unpublished: 0,
      computers: status.computers ?? [],
      lastSyncAt: status.config?.lastSyncAt ?? null,
    }),
    workbench_sync_stop: () => {
      status.config = null;
      return status;
    },
    workbench_sync_forget_computer: ({ deviceId }: { deviceId: string }) => {
      status.computers = status.computers?.filter(
        (computer) => computer.deviceId !== deviceId,
      );
      status.devices = status.devices.filter(
        (device) => device.deviceId !== deviceId,
      );
      return status;
    },
    workbench_sync_read_version: ({ versionId }: { versionId: string }) =>
      versionId === "layout"
        ? {
            "pipeline.workspace.workspaceId": "ws-minwage",
            "pipeline.workspace.sessionId": "ses-referee",
          }
        : {
            title: "Identification and robustness checks",
            draft:
              versionId === "remote"
                ? "Compare clustered standard errors."
                : "Check the event study specification.",
          },
  };
}
