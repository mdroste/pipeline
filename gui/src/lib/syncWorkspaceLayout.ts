import type { WorkspaceLayout } from "./dropboxSyncClient";

// Match the backend allowlist. File buffers, credentials, tool approvals, and
// global provider preferences are deliberately not workspace layout.
const exact = new Set([
  "pipeline.workspace.workspaceId",
  "pipeline.workspace.sessionId",
  "pipeline.ui.workspaceNavRailMode",
  "pipeline.projects.pinned",
]);
const prefixes = [
  "pipeline.desk.",
  "pipeline.files.layout.",
  "pipeline.files.explorerWidth.",
  "pipeline.workspace.view.",
  "pipeline.workspace.assistantWidth.",
  "pipeline.workspace.assistantHeight.",
  "pipeline.workspace.assistantDock.",
  "pipeline.workspace.openConversations.",
  "pipeline.workspace.pins.",
];
export const isSyncLayoutKey = (key: string) =>
  exact.has(key) || prefixes.some((prefix) => key.startsWith(prefix));
const BACKUP = "pipeline.sync.previousLayout";

export function validateSyncLayout(value: unknown): WorkspaceLayout {
  if (!value || typeof value !== "object" || Array.isArray(value))
    throw new Error("This device has no valid workspace layout.");
  const entries = Object.entries(value);
  const bytes = (text: string) => new TextEncoder().encode(text).length;
  if (
    entries.length > 1000 ||
    bytes(JSON.stringify(value)) > 512 * 1024 ||
    entries.some(
      ([key, item]) =>
        !isSyncLayoutKey(key) ||
        bytes(key) > 300 ||
        typeof item !== "string" ||
        bytes(item) > 64 * 1024,
    )
  )
    throw new Error(
      "This workspace layout contains unsupported preferences or is too large.",
    );
  return Object.fromEntries(entries) as WorkspaceLayout;
}
export function captureSyncLayout(
  storage: Storage = localStorage,
): WorkspaceLayout {
  const result: WorkspaceLayout = {};
  for (let index = 0; index < storage.length; index++) {
    const key = storage.key(index);
    if (key && isSyncLayoutKey(key)) result[key] = storage.getItem(key) ?? "";
  }
  return validateSyncLayout(result);
}
function replaceLayout(layout: WorkspaceLayout, storage: Storage) {
  for (const key of Object.keys(captureSyncLayout(storage)))
    if (!(key in layout)) storage.removeItem(key);
  for (const [key, value] of Object.entries(layout))
    storage.setItem(key, value);
}
export function restoreSyncLayout(
  value: unknown,
  storage: Storage = localStorage,
) {
  const layout = validateSyncLayout(value);
  const previous = captureSyncLayout(storage);
  storage.setItem(BACKUP, JSON.stringify(previous)); // Fail before changing anything if storage is full.
  try {
    replaceLayout(layout, storage);
  } catch (cause) {
    replaceLayout(previous, storage);
    throw cause;
  }
}
export function undoSyncLayout(storage: Storage = localStorage) {
  const saved = storage.getItem(BACKUP);
  if (!saved)
    throw new Error(
      "No previous workspace layout is available on this computer.",
    );
  const previous = validateSyncLayout(JSON.parse(saved));
  const current = captureSyncLayout(storage);
  try {
    replaceLayout(previous, storage);
    storage.removeItem(BACKUP);
  } catch (cause) {
    replaceLayout(current, storage);
    throw cause;
  }
}
export const hasSyncLayoutBackup = () => localStorage.getItem(BACKUP) !== null;
