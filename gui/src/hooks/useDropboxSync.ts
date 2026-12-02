import { useEffect, useSyncExternalStore } from "react";
import {
  dropboxSyncClient,
  type SyncResolution,
  type SyncStatus,
} from "../lib/dropboxSyncClient";
import { captureSyncLayout } from "../lib/syncWorkspaceLayout";
import { flushDrafts } from "../lib/flushDrafts";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { appEvents } from "../lib/appEvents";

interface SyncState {
  status: SyncStatus | null;
  busy: boolean;
  error: string;
  incoming: boolean;
}
let state: SyncState = {
  status: null,
  busy: false,
  error: "",
  incoming: false,
};
const listeners = new Set<() => void>();
const update = (patch: Partial<SyncState>) => {
  state = { ...state, ...patch };
  for (const listener of listeners) listener();
};
const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
};
const valid = (value: SyncStatus) =>
  !!value &&
  typeof value === "object" &&
  Array.isArray(value.conflicts) &&
  Array.isArray(value.devices);

export async function refreshDropboxSync() {
  try {
    const status = await dropboxSyncClient.status();
    if (!valid(status)) throw new Error("Dropbox sync status is unavailable.");
    update({ status, error: "" });
    return status;
  } catch (cause) {
    update({ error: workbenchErrorMessage(cause) });
    return null;
  }
}
export async function runDropboxSync(
  resolution: SyncResolution | null = null,
  quiet = false,
) {
  if (state.busy) return;
  update({ busy: true });
  try {
    flushDrafts();
    const status = await dropboxSyncClient.sync(
      captureSyncLayout(),
      resolution,
    );
    update({
      status,
      error: "",
      incoming: state.incoming || status.received > 0,
    });
    if (status.received) appEvents.emit("conversations-changed", {});
    return status;
  } catch (cause) {
    // Busy native work is a temporary deferral for the background timer.
    const message = workbenchErrorMessage(cause);
    const deferred =
      cause &&
      typeof cause === "object" &&
      "code" in cause &&
      cause.code === "storage_conflict" &&
      /^Stop or finish (the Workspace turn|local jobs) before changing private storage/.test(
        message,
      );
    if (!quiet || !deferred) update({ error: message });
    if (!quiet) throw cause;
  } finally {
    update({ busy: false });
  }
}
export async function configureDropboxSync(
  request: Parameters<typeof dropboxSyncClient.configure>[0],
) {
  if (state.busy) throw new Error("Wait for the current sync to finish.");
  update({ busy: true });
  try {
    const status = await dropboxSyncClient.configure(request);
    update({ status, error: "" });
    return status;
  } catch (cause) {
    update({ error: workbenchErrorMessage(cause) });
    throw cause;
  } finally {
    update({ busy: false });
  }
}
export const dismissIncomingSyncNotice = () => update({ incoming: false });

export function useDropboxSync() {
  const current = useSyncExternalStore(subscribe, () => state);
  useEffect(() => {
    if (!state.status) void refreshDropboxSync();
  }, []);
  return current;
}
export function useDropboxSyncBackground() {
  const current = useDropboxSync();
  useEffect(() => {
    const tick = () => {
      if (
        !state.status?.config?.enabled ||
        state.busy ||
        document.visibilityState === "hidden"
      )
        return;
      const target = document.activeElement;
      if (
        target instanceof HTMLElement &&
        (target.matches("input,textarea,select,[contenteditable=true]") ||
          target.closest('[role="dialog"]'))
      )
        return;
      if (document.querySelector('[role="dialog"]')) return;
      void runDropboxSync(null, true);
    };
    const timer = window.setInterval(tick, 30_000);
    window.addEventListener("focus", tick);
    return () => {
      clearInterval(timer);
      window.removeEventListener("focus", tick);
    };
  }, []);
  return current;
}
