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

const LIMITS = { entries: 1000, bytes: 512 * 1024, key: 300, value: 64 * 1024 };
const utf8 = (text: string) => new TextEncoder().encode(text).length;
// File panes for conversations, runs, tasks and saved revisions stay on this
// computer. There is one per conversation, so over time they would outgrow
// the layout limit; only each project's working-copy pane travels.
const localPane =
  /^pipeline\.files\.(layout|explorerWidth)\.(?!workspace:[^:]+:working$)/;
const isPortableKey = (key: string) =>
  isSyncLayoutKey(key) && !localPane.test(key);
const storedKeys = (storage: Storage, include: (key: string) => boolean) => {
  const keys: string[] = [];
  for (let index = 0; index < storage.length; index++) {
    const key = storage.key(index);
    if (key && include(key)) keys.push(key);
  }
  return keys;
};

/** Checks a layout from another computer, or a saved one when `strict` is off. */
export function validateSyncLayout(
  value: unknown,
  strict = true,
): WorkspaceLayout {
  if (!value || typeof value !== "object" || Array.isArray(value))
    throw new Error("This device has no valid workspace layout.");
  const entries = Object.entries(value);
  if (
    entries.some(
      ([key, item]) => !isSyncLayoutKey(key) || typeof item !== "string",
    ) ||
    (strict &&
      (entries.length > LIMITS.entries ||
        utf8(JSON.stringify(value)) > LIMITS.bytes ||
        entries.some(
          ([key, item]) =>
            utf8(key) > LIMITS.key || utf8(item as string) > LIMITS.value,
        )))
  )
    throw new Error(
      "This workspace layout contains unsupported preferences or is too large.",
    );
  return Object.fromEntries(entries) as WorkspaceLayout;
}
/** The portable layout, cut to fit the sync limits rather than failing. */
export function captureSyncLayout(
  storage: Storage = localStorage,
): WorkspaceLayout {
  const result: WorkspaceLayout = {};
  let bytes = 2;
  let count = 0;
  const keys = storedKeys(storage, isPortableKey).sort(
    (left, right) => Number(!exact.has(left)) - Number(!exact.has(right)),
  );
  for (const key of keys) {
    const value = storage.getItem(key) ?? "";
    const size = utf8(JSON.stringify(key)) + utf8(JSON.stringify(value)) + 2;
    if (utf8(key) > LIMITS.key || utf8(value) > LIMITS.value) continue;
    if (count >= LIMITS.entries || bytes + size > LIMITS.bytes) continue;
    result[key] = value;
    bytes += size;
    count++;
  }
  return result;
}
function storedLayout(storage: Storage): WorkspaceLayout {
  return Object.fromEntries(
    storedKeys(storage, isPortableKey).map((key) => [
      key,
      storage.getItem(key) ?? "",
    ]),
  );
}
function replaceLayout(layout: WorkspaceLayout, storage: Storage) {
  for (const key of storedKeys(storage, isPortableKey))
    if (!(key in layout)) storage.removeItem(key);
  for (const [key, value] of Object.entries(layout))
    storage.setItem(key, value);
}
export function restoreSyncLayout(
  value: unknown,
  storage: Storage = localStorage,
) {
  const layout = validateSyncLayout(value);
  const previous = storedLayout(storage);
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
  const previous = validateSyncLayout(JSON.parse(saved), false);
  const current = storedLayout(storage);
  try {
    replaceLayout(previous, storage);
    storage.removeItem(BACKUP);
  } catch (cause) {
    replaceLayout(current, storage);
    throw cause;
  }
}
export const hasSyncLayoutBackup = () => localStorage.getItem(BACKUP) !== null;
