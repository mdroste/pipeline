import { useEffect, useSyncExternalStore } from "react";
import { listenConversationEvents } from "../lib/workbench/events";
import {
  dropboxSyncClient,
  isExistingLibrary,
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
// The sync or folder change in progress. Work the user asked for waits for
// it instead of being dropped; background passes skip a busy turn.
let inFlight: Promise<unknown> | null = null;
async function exclusive<T>(quiet: boolean, work: () => Promise<T>) {
  while (inFlight) {
    if (quiet) return undefined;
    await inFlight.catch(() => {});
  }
  const run = work();
  inFlight = run;
  update({ busy: true });
  try {
    return await run;
  } finally {
    inFlight = null;
    update({ busy: false });
  }
}
export function runDropboxSync(
  resolution: SyncResolution | null = null,
  quiet = false,
) {
  return exclusive(quiet, () => syncOnce(resolution, quiet));
}
/** Reloads the lists that show what other computers may have changed. */
function announceChanges() {
  appEvents.emit("conversations-changed", {});
  appEvents.emit("projects-changed", {});
  const workspaceId = localStorage.getItem("pipeline.workspace.workspaceId");
  if (!workspaceId) return;
  appEvents.emit("project-folders-changed", { workspaceId });
  appEvents.emit("project-notes-changed", { workspaceId });
}
/** Writes everything there is to send, a batch at a time. */
async function writeChanges(status: SyncStatus) {
  for (;;) {
    const sent = await dropboxSyncClient.publish();
    status = {
      ...status,
      config: status.config && {
        ...status.config,
        lastSyncAt: sent.lastSyncAt,
      },
      published: status.published + sent.published,
      unpublished: sent.remaining,
      computers: sent.remaining ? status.computers : sent.computers,
    };
    update({ status });
    if (!sent.remaining) return status;
  }
}
async function syncOnce(resolution: SyncResolution | null, quiet: boolean) {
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
    if (status.received) announceChanges();
    return await writeChanges(status);
  } catch (cause) {
    // Busy native work is a temporary deferral for the background timer.
    const message = workbenchErrorMessage(cause);
    const deferred =
      cause &&
      typeof cause === "object" &&
      "code" in cause &&
      cause.code === "storage_conflict" &&
      /^Stop or finish (the running responses|the Workspace turn|local jobs) before changing private storage/.test(
        message,
      );
    if (!quiet || !deferred) update({ error: message });
    if (!quiet) throw cause;
  }
}
export const configureDropboxSync = (
  request: Parameters<typeof dropboxSyncClient.configure>[0],
) => changeSettings(() => dropboxSyncClient.configure(request));
export const stopDropboxSync = () =>
  changeSettings(() => dropboxSyncClient.stop());
export const forgetSyncComputer = (deviceId: string) =>
  changeSettings(() => dropboxSyncClient.forgetComputer(deviceId));
async function changeSettings(work: () => Promise<SyncStatus>) {
  const status = await exclusive(false, async () => {
    try {
      return await work();
    } catch (cause) {
      // A question for the researcher, asked by the caller; not a failure.
      if (!isExistingLibrary(cause))
        update({ error: workbenchErrorMessage(cause) });
      throw cause;
    }
  });
  update({ status, error: "" });
  return status;
}
export const dismissIncomingSyncNotice = () => update({ incoming: false });

export function useDropboxSync() {
  const current = useSyncExternalStore(subscribe, () => state);
  useEffect(() => {
    if (!state.status) void refreshDropboxSync();
  }, []);
  return current;
}
const INTERVAL_MS = 30_000;
/** The first pass waits for the page Pipeline opens on to load. */
const LAUNCH_MS = 2_000;
/** A pause this long counts as having stopped typing. */
const TYPING_MS = 5_000;
/** The end of a response is saved just before its conversation is free. */
const RESPONSE_MS = 1_000;
const DIALOG = '[role="dialog"], dialog[open]';
// Some panels stay in the page while closed so their drafts survive; a hidden
// dialog must not hold background sync off.
const shown = (dialog: Element | null) =>
  !!dialog && !dialog.closest("[hidden], [inert]");

/**
 * Syncs without being asked: when Pipeline opens, after each response, when
 * the window is hidden, when it comes back, and every 30 seconds while it is
 * visible. Rust syncs once more as Pipeline quits. A pass waits for a pause in
 * typing, since it asks editors to keep their drafts and can bring in changes.
 */
export function useDropboxSyncBackground() {
  const current = useDropboxSync();
  const enabled = !!current.status?.config?.enabled;
  const unknown = !current.status;
  useEffect(() => {
    if (!unknown) return;
    // The store can be busy as Pipeline opens; keep asking whether to sync.
    const timer = window.setInterval(
      () => void refreshDropboxSync(),
      INTERVAL_MS,
    );
    return () => window.clearInterval(timer);
  }, [unknown]);
  useEffect(() => {
    if (!enabled) return;
    // Something is worth sending even if the window is hidden.
    let owed = true;
    let typedAt = -Infinity;
    let next: number | undefined;
    const soon = (delay: number) => {
      window.clearTimeout(next);
      next = window.setTimeout(() => void attempt(), delay);
    };
    const attempt = async () => {
      if (document.visibilityState === "hidden" && !owed) return;
      if (Array.from(document.querySelectorAll(DIALOG)).some(shown)) return;
      const pause = TYPING_MS - (performance.now() - typedAt);
      if (pause > 0) return soon(pause);
      // A response that ends during the pass is owed another.
      const before = owed;
      owed = false;
      const status = await runDropboxSync(null, true);
      if (!status) owed ||= before;
      else if (status.progress?.length) owed = true;
    };
    const typed = () => {
      typedAt = performance.now();
    };
    const visibility = () => {
      if (document.visibilityState !== "hidden") return;
      owed = true;
      // The person has left, so nothing they are typing can be interrupted.
      typedAt = -Infinity;
      void attempt();
    };
    const back = () => void attempt();
    soon(LAUNCH_MS);
    const timer = window.setInterval(back, INTERVAL_MS);
    const responses = listenConversationEvents(({ payload }) => {
      if (!["turnCompleted", "connectionClosed"].includes(payload.kind)) return;
      owed = true;
      soon(RESPONSE_MS);
    });
    window.addEventListener("focus", back);
    window.addEventListener("input", typed, true);
    window.addEventListener("keydown", typed, true);
    document.addEventListener("visibilitychange", visibility);
    return () => {
      window.clearInterval(timer);
      window.clearTimeout(next);
      void responses.then((stop) => stop()).catch(() => undefined);
      window.removeEventListener("focus", back);
      window.removeEventListener("input", typed, true);
      window.removeEventListener("keydown", typed, true);
      document.removeEventListener("visibilitychange", visibility);
    };
  }, [enabled]);
  return current;
}
