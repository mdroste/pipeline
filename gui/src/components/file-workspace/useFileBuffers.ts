import { legacyManuscriptPaths } from "../../lib/manuscriptDraftStorage";
import { useDraftFlush } from "../../hooks/useDraftFlush";
import {
  readFileDraft,
  writeFileDraft,
  publishFileDraft,
  subscribeFileDrafts,
  fileDraftKey,
  listFileDraftPaths,
  removeFileDraft,
  moveFileDrafts,
} from "../../lib/sharedFileDrafts";
// Open files and their drafts. Unsaved text survives tab switches, restarts and
// eviction from memory; a clean file can always be read again.
import { useCallback, useEffect, useRef, useState } from "react";
import type { FileAdapter, FilePreview } from "../../lib/fileWorkspaceClient";
import { movedPath } from "../../lib/fileTree";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export interface Buffer {
  file: FilePreview;
  draft: string;
  status: string;
  /** The last check found no file here. It stays watched until it returns. */
  missing?: boolean;
  /**
   * `file` keeps the text a draft started from, but the file on disk has
   * changed since. Discarding the draft must read the file again.
   */
  stale?: boolean;
}
/** Clean files kept in memory beyond the ones on screen. */
const RETAINED_CLEAN = 12;

export const isDirty = (buffer: Buffer) =>
  buffer.file.editable && buffer.draft !== buffer.file.text;

/** Retained drafts are owned by the shared repository, including memory fallback. */
export const unsavedDraftPaths = (adapterId: string) => {
  try {
    return listFileDraftPaths(adapterId);
  } catch {
    return [];
  }
};
export const unsavedManuscriptPaths = (workspaceId: string) => {
  try {
    return legacyManuscriptPaths(workspaceId);
  } catch {
    return [];
  }
};

export function useFileBuffers({
  adapter,
  onSaved,
  onConflict,
  setError,
}: {
  adapter: FileAdapter;
  onSaved?: () => void;
  onConflict: (path: string) => void;
  setError: (message: string) => void;
}) {
  const [buffers, setBuffers] = useState<Record<string, Buffer>>({});
  const latest = useRef(buffers);
  latest.current = buffers;
  const owner = useRef({});
  /**
   * Every change builds on `latest.current` and stores the result there at
   * once. A functional update would not reach `latest.current` until render,
   * so a later change in the same task would overwrite it.
   */
  const commit = useCallback(
    (change: (old: Record<string, Buffer>) => Record<string, Buffer>) => {
      const next = change(latest.current);
      if (next === latest.current) return;
      latest.current = next;
      setBuffers(next);
    },
    [],
  );
  useEffect(
    () =>
      subscribeFileDrafts(adapter.id, (value, source) => {
        if (source === owner.current) return;
        const old = latest.current[value.file.path];
        if (!old || !old.file.editable) return;
        commit((buffers) => ({
          ...buffers,
          [value.file.path]: {
            ...old,
            file: { ...old.file, ...value.file },
            draft: value.draft,
            status: "",
          },
        }));
      }),
    [adapter.id, commit],
  );
  const [saving, setSaving] = useState<string | null>(null);
  const pending = useRef(new Map<string, Promise<void>>());
  const retainTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const recent = useRef<string[]>([]);
  const alive = useRef(true);
  const adapterRef = useRef(adapter);
  adapterRef.current = adapter;
  const release = useCallback((file: FilePreview | undefined) => {
    if (file?.streamToken) adapterRef.current.release?.(file.streamToken);
  }, []);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
      for (const buffer of Object.values(latest.current)) release(buffer.file);
    };
  }, [release]);
  const draftKey = useCallback(
    (path: string) => fileDraftKey(adapter.id, path),
    [adapter.id],
  );
  /** The retained draft of a file that is gone, as a buffer, or null. */
  const missingFileDraft = useCallback(
    (path: string, cause: unknown): Buffer | null => {
      if ((cause as { code?: unknown } | null)?.code !== "file_missing")
        return null;
      let retained: ReturnType<typeof readFileDraft> = null;
      try {
        retained = readFileDraft(adapter.id, path);
      } catch {
        return null;
      }
      if (!retained) return null;
      return {
        file: {
          path,
          hash: retained.file.hash,
          text: retained.file.text,
          bytes: new TextEncoder().encode(retained.file.text).length,
          base64: null,
          mime: "text/plain",
          editable: true,
          truncated: false,
          externalPath: null,
          stamp: null,
        },
        draft: retained.draft,
        missing: true,
        status: "This file was moved or deleted. Your draft is still open.",
      };
    },
    [adapter.id],
  );
  const load = useCallback(
    async (
      path: string,
      reload: boolean | "discard" = false,
      preview?: FilePreview,
    ) => {
      recent.current = [...recent.current.filter((p) => p !== path), path];
      if (!reload && latest.current[path]) return;
      if (pending.current.has(path)) {
        release(preview);
        return pending.current.get(path);
      }
      const before = latest.current[path];
      const operation = (async () => {
        let file: FilePreview;
        try {
          file = preview ?? (await adapter.read(path));
        } catch (cause) {
          // A file deleted while its tab held only a retained draft (never
          // read since a restart) opens the draft rather than losing its tab.
          const retained = reload ? null : missingFileDraft(path, cause);
          if (!retained || !alive.current) throw cause;
          commit((old) => (old[path] ? old : { ...old, [path]: retained }));
          return;
        }
        let draft = file.text ?? "";
        let base = file;
        let status = "";
        if (!reload && file.editable) {
          try {
            const retained = readFileDraft(adapter.id, path);
            if (
              typeof retained?.draft === "string" &&
              retained.draft !== file.text &&
              typeof retained?.file?.hash === "string" &&
              typeof retained?.file?.text === "string" &&
              retained.file.path === path
            ) {
              draft = retained.draft;
              base = {
                ...file,
                hash: retained.file.hash,
                text: retained.file.text,
              };
              status =
                file.hash === base.hash
                  ? "Restored unsaved draft"
                  : "Restored draft; the file changed externally. Compare with the current file or reload before saving.";
            }
          } catch {
            /* Invalid draft ignored. */
          }
        }
        // Only a confirmed Reload may replace a draft, and never one that
        // changed during this read.
        const kept = (buffer: Buffer | undefined) =>
          Boolean(
            reload &&
            buffer &&
            (buffer !== before || (reload !== "discard" && isDirty(buffer))),
          );
        const edited = kept(latest.current[path]);
        release(edited ? file : before?.file);
        if (!alive.current) {
          if (!edited) release(file);
          return;
        }
        commit((old) => ({
          ...old,
          [path]: kept(old[path])
            ? {
                ...old[path],
                status:
                  "The file was not reloaded because you made more edits. Your draft is still open.",
              }
            : { file: base, draft, status, stale: file.hash !== base.hash },
        }));
      })();
      pending.current.set(path, operation);
      try {
        await operation;
      } finally {
        pending.current.delete(path);
      }
    },
    [adapter, commit, draftKey, missingFileDraft, release],
  );
  const persisted = useRef(new WeakMap<Buffer, string>());
  const retain = useCallback(
    (values: Record<string, Buffer>, force = false) => {
      if (values !== latest.current) return true;
      let retained = true;
      for (const [path, buffer] of Object.entries(values)) {
        if (
          !buffer.file.editable ||
          (!force && persisted.current.get(buffer) === draftKey(path))
        )
          continue;
        try {
          writeFileDraft(
            adapter.id,
            {
              file: {
                path,
                hash: buffer.file.hash,
                text: buffer.file.text ?? "",
              },
              draft: buffer.draft,
            },
            owner.current,
          );
          persisted.current.set(buffer, draftKey(path));
        } catch {
          if (!isDirty(buffer)) continue;
          retained = false;
          if (alive.current)
            setError(
              "Couldn't keep your draft because draft storage is full. Save your files before closing Pipeline.",
            );
        }
      }
      return retained;
    },
    [adapter.id, draftKey, setError],
  );
  useEffect(() => {
    const timer = setTimeout(() => retain(buffers), 250);
    retainTimer.current = timer;
    return () => clearTimeout(timer);
  }, [buffers, retain]);
  useDraftFlush(() => retain(latest.current, true));
  /** Forget clean files beyond the limit. Dirty ones keep their drafts. */
  const evict = useCallback(
    (onScreen: (string | null | undefined)[]) => {
      const keep = new Set(onScreen.filter(Boolean));
      const clean = recent.current.filter((path) => {
        const buffer = latest.current[path];
        return buffer && !keep.has(path) && !isDirty(buffer);
      });
      const excess = clean.slice(0, Math.max(0, clean.length - RETAINED_CLEAN));
      if (!excess.length) return;
      recent.current = recent.current.filter((p) => !excess.includes(p));
      for (const path of excess) release(latest.current[path]?.file);
      commit((old) => {
        const next = { ...old };
        for (const path of excess) delete next[path];
        return next;
      });
    },
    [commit, release],
  );
  const update = useCallback(
    (path: string, change: (buffer: Buffer) => Buffer) => {
      const current = latest.current[path];
      if (!current) return;
      const buffer = change(current);
      commit((old) => ({ ...old, [path]: buffer }));
      if (buffer.file.editable)
        publishFileDraft(
          adapter.id,
          {
            file: {
              path,
              hash: buffer.file.hash,
              text: buffer.file.text ?? "",
            },
            draft: buffer.draft,
          },
          owner.current,
        );
    },
    [adapter.id, commit],
  );
  const save = async (path: string, replacement?: string) => {
    const buffer = latest.current[path];
    if (!buffer || !adapter.save || !buffer.file.editable || saving) return;
    setSaving(path);
    setError("");
    const text = replacement ?? buffer.draft;
    try {
      const hash = await adapter.save(buffer.file, text);
      const refreshed = buffer.file.streamToken
        ? await adapter.read(path).catch(() => undefined)
        : undefined;
      const current =
        alive.current && refreshed?.hash === hash ? refreshed : undefined;
      if (!current) release(refreshed);
      if (!alive.current) return;
      if (current) release(latest.current[path]?.file);
      update(path, (old) => ({
        ...old,
        file: current ?? {
          ...old.file,
          hash,
          text,
          bytes: new TextEncoder().encode(text).length,
        },
        stale: false,
        draft:
          replacement !== undefined && old.draft === buffer.draft
            ? text
            : old.draft,
        status: "Saved",
      }));
      retain(latest.current);
      onSaved?.();
      return latest.current[path]?.draft === text;
    } catch (e) {
      if ((e as { code?: unknown } | null)?.code !== "storage_conflict") {
        setError(`Couldn't save ${path}. ${workbenchErrorMessage(e)}`);
        return;
      }
      // A conflict means either a newer copy of the file or a save refused for
      // now, such as by a running response, a local job, or a Git action. The
      // file's current hash tells them apart, and a refusal says its own reason.
      let changed: boolean;
      try {
        const current = await adapter.read(path);
        release(current);
        changed = current.hash !== buffer.file.hash;
      } catch (readError) {
        if (alive.current)
          setError(
            `Couldn't check ${path} on disk. ${workbenchErrorMessage(readError)}`,
          );
        return;
      }
      if (!alive.current) return;
      update(path, (old) => ({
        ...old,
        stale: old.stale || changed,
        status: changed
          ? "The file changed elsewhere after you opened it. Compare with the current file to keep your draft, or reload to discard it."
          : workbenchErrorMessage({
              message: (e as { message?: unknown }).message,
            }),
      }));
    } finally {
      setSaving(null);
    }
  };
  // Adopt the file's current bytes as the base and keep the draft, so Changes
  // shows the draft against the current file and Save can replace it.
  const compareWithCurrent = async (path: string) => {
    setError("");
    try {
      const current = await adapter.read(path);
      if (!alive.current) return release(current);
      release(latest.current[path]?.file);
      update(path, (old) => ({
        ...old,
        file: current,
        stale: false,
        status:
          "Changes now compares your draft with the current file. Saving replaces the current file with your draft.",
      }));
      onConflict(path);
    } catch (e) {
      if (alive.current)
        setError(`Couldn't read ${path}. ${workbenchErrorMessage(e)}`);
    }
  };
  /** Tabs not read since a restart hold their drafts only in storage. */
  const moveRetainedDrafts = useCallback(
    (from: string, to: string) => {
      try {
        moveFileDrafts(adapter.id, from, to);
      } catch {
        setError(
          "Couldn't keep your draft because draft storage is full. Save your files before closing Pipeline.",
        );
      }
    },
    [adapter.id, setError],
  );
  /** Carry open files, and their drafts, across a rename or move. */
  const remap = useCallback(
    (from: string, to: string) => {
      // React may defer the render that cancels the old draft's pending write.
      if (retainTimer.current !== null) clearTimeout(retainTimer.current);
      moveRetainedDrafts(from, to);
      const moved = Object.keys(latest.current).flatMap((path) => {
        const next = movedPath(path, from, to);
        return next ? [[path, next] as const] : [];
      });
      recent.current = recent.current.map((p) => movedPath(p, from, to) ?? p);
      for (const [path] of moved) {
        try {
          removeFileDraft(adapter.id, path);
        } catch {
          /* The next retain rewrites the draft under its new path. */
        }
      }
      commit((old) => {
        const next = { ...old };
        for (const [path, target] of moved) {
          if (!old[path]) continue;
          delete next[path];
          next[target] = {
            ...old[path],
            file: { ...old[path].file, path: target },
          };
        }
        return next;
      });
      return moved.map(([, target]) => target);
    },
    [commit, draftKey, moveRetainedDrafts],
  );
  /** Drop a file that left the project, unless it holds unsaved text. */
  const forget = useCallback(
    (path: string) => {
      const buffer = latest.current[path];
      if (!buffer || isDirty(buffer)) return false;
      release(buffer.file);
      recent.current = recent.current.filter((p) => p !== path);
      commit((old) => {
        const next = { ...old };
        delete next[path];
        return next;
      });
      return true;
    },
    [commit, release],
  );
  return {
    buffers,
    latest,
    saving,
    load,
    retain,
    evict,
    update,
    save,
    compareWithCurrent,
    remap,
    forget,
    release,
  };
}
