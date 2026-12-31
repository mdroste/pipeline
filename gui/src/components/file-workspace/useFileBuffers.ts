import { legacyManuscriptPaths } from "../../lib/manuscriptDraftStorage";
import { useDraftFlush } from "../../hooks/useDraftFlush";
import {
  readFileDraft,
  writeFileDraft,
  publishFileDraft,
  subscribeFileDrafts,
  fileDraftKey,
  listFileDraftPaths,
  moveFileDrafts,
} from "../../lib/sharedFileDrafts";
// Open files and their drafts. Unsaved text survives tab switches, restarts and
// eviction from memory; a clean file can always be read again.
import { useCallback, useEffect, useRef, useState } from "react";
import type { FileAdapter, FilePreview } from "../../lib/fileWorkspaceClient";
import { movedPath, pathIndex } from "../../lib/fileTree";
import { couldnt, workbenchErrorMessage } from "../../lib/workbenchError";
import {
  alreadyExists,
  COMPARED_WITH_DRAFT,
  hasOwnDraft,
  isFileMissing,
  MISSING_FILE,
  MISSING_WITH_DRAFT,
} from "./draftOfMissingFile";

export const CHANGED_ON_DISK =
  "The file changed on disk. Compare with the current file to keep your draft, or reload to discard it.";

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

/** A draft with no file left to save it to. */
export const isStranded = (buffer: Buffer) =>
  buffer.missing === true && isDirty(buffer);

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
  const [buffers, setBuffers] = useState(() => pathIndex<Buffer>());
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
        commit((buffers) =>
          pathIndex(buffers, {
            [value.file.path]: {
              ...old,
              file: { ...old.file, ...value.file },
              draft: value.draft,
              status: "",
            },
          }),
        );
      }),
    [adapter.id, commit],
  );
  const [saving, setSaving] = useState<string | null>(null);
  /** The file being written. A save of another file waits until it is done. */
  const writing = useRef<{ path: string; done: Promise<void> } | null>(null);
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
      if (!isFileMissing(cause)) return null;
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
        status: MISSING_WITH_DRAFT,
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
          commit((old) =>
            old[path] ? old : pathIndex(old, { [path]: retained }),
          );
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
                  : "Restored draft. The file changed externally. Compare with the current file or reload before saving.";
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
        commit((old) =>
          pathIndex(old, {
            [path]: kept(old[path])
              ? {
                  ...old[path],
                  status:
                    "The file was not reloaded because you made more edits. Your draft is still open.",
                }
              : { file: base, draft, status, stale: file.hash !== base.hash },
          }),
        );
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
              "Couldn’t keep your draft because draft storage is full. Save your files before closing Pipeline.",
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
        const next = pathIndex(old);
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
      commit((old) => pathIndex(old, { [path]: buffer }));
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
  /** Notes that an open file is gone when that is why `cause` happened, so the
   * pane offers what still works. */
  const noteMissing = useCallback(
    (path: string, cause: unknown) => {
      if (!isFileMissing(cause) || !latest.current[path]) return false;
      update(path, (old) => ({
        ...old,
        missing: true,
        status: isDirty(old) ? MISSING_WITH_DRAFT : MISSING_FILE,
      }));
      return true;
    },
    [update],
  );
  /** Waits for the save in progress. False when it is this file's own, or when
   * Files closed meanwhile, which keeps the draft. */
  const waitToWrite = async (path: string) => {
    if (writing.current?.path === path) return false;
    await writing.current?.done;
    return alive.current;
  };
  /** Marks `path` as being written, until the returned function is called. */
  const startWriting = (path: string) => {
    let finish = () => {};
    const turn = { path, done: new Promise<void>((done) => (finish = done)) };
    writing.current = turn;
    setSaving(path);
    return () => {
      if (writing.current !== turn) return;
      writing.current = null;
      setSaving(null);
      finish();
    };
  };
  const save = async (path: string, replacement?: string) => {
    while (writing.current) if (!(await waitToWrite(path))) return;
    const buffer = latest.current[path];
    if (!buffer || !adapter.save || !buffer.file.editable) return;
    const finish = startWriting(path);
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
        if (!alive.current || noteMissing(path, e)) return;
        setError(couldnt(`save ${path}`, e));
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
        if (alive.current && !noteMissing(path, readError))
          setError(couldnt(`check ${path} on disk`, readError));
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
      finish();
    }
  };
  // Adopt the file's current bytes as the base and keep the draft, so Unsaved
  // changes shows the draft against the current file and Save can replace it.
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
        status: COMPARED_WITH_DRAFT,
      }));
      onConflict(path);
    } catch (e) {
      if (alive.current && !noteMissing(path, e))
        setError(couldnt(`read ${path}`, e));
    }
  };
  /** The file of a stranded draft may be back. If so its usual actions work. */
  const recheckMissing = async (path: string) => {
    const current = await adapter.read(path).catch(() => undefined);
    const buffer = latest.current[path];
    if (!current || !alive.current || !buffer?.missing) {
      release(current);
      return false;
    }
    const saved = current.text === buffer.draft;
    if (saved || current.hash === buffer.file.hash) {
      release(buffer.file);
      update(path, (old) => ({
        ...old,
        file: current,
        missing: false,
        stale: false,
        status: saved ? "Saved" : "",
      }));
    } else {
      release(current);
      update(path, (old) => ({
        ...old,
        file: { ...old.file, stamp: current.stamp },
        missing: false,
        stale: true,
        status: CHANGED_ON_DISK,
      }));
    }
    return true;
  };
  /** Saves a draft whose file came back while the researcher chose its old name. If
   * the file changed meanwhile, the pane says so and the draft waits. */
  const saveReturned = async (path: string) => {
    const buffer = latest.current[path];
    if (buffer && !buffer.missing && !buffer.stale && isDirty(buffer))
      await save(path);
  };
  /**
   * Save a stranded draft as a new file. The draft stays where it is until the
   * new file holds it. `follow` then carries the open tab, and the draft with
   * whatever was typed meanwhile, to the new path.
   */
  const saveAsNew = async (
    path: string,
    target: string,
    follow: (from: string, to: string) => boolean | void,
  ) => {
    while (writing.current) if (!(await waitToWrite(path))) return;
    const buffer = latest.current[path];
    if (!buffer || !adapter.saveNew || !buffer.file.editable) return;
    if (target === path && !buffer.missing) return saveReturned(path);
    if (target !== path) {
      const other = latest.current[target];
      if (
        (other && isDirty(other)) ||
        unsavedDraftPaths(adapter.id).includes(target)
      )
        return setError(hasOwnDraft(target));
    }
    const finish = startWriting(path);
    setError("");
    const text = buffer.draft;
    try {
      const hash = await adapter.saveNew(target, text);
      const read = await adapter.read(target).catch(() => undefined);
      const current = alive.current && read?.hash === hash ? read : undefined;
      if (!current) release(read);
      if (!alive.current) return;
      if (target !== path) {
        const prior = latest.current[target]?.file;
        if (follow(path, target) === false) {
          release(current);
          return;
        }
        release(prior);
      }
      update(target, (old) => ({
        ...old,
        file: current ?? {
          ...old.file,
          hash,
          text,
          bytes: new TextEncoder().encode(text).length,
        },
        missing: false,
        stale: false,
        status: "Saved",
      }));
      retain(latest.current);
      onSaved?.();
    } catch (e) {
      const taken = await adapter.read(target).then(
        (file) => {
          release(file);
          return true;
        },
        () => false,
      );
      if (!alive.current) return;
      if (target === path && taken) {
        await recheckMissing(path);
        finish();
        return saveReturned(path);
      }
      const { message } = (e ?? {}) as { message?: unknown };
      setError(
        taken ? alreadyExists(target) : couldnt(`save ${target}`, { message }),
      );
    } finally {
      finish();
    }
  };
  /** Carry open files, and their drafts, across a rename or move. */
  const remap = useCallback(
    (from: string, to: string) => {
      try {
        const collision = Object.entries(latest.current).find(
          ([path, b]) => isDirty(b) && movedPath(path, to, "") !== null,
        );
        if (collision) throw new Error(hasOwnDraft(collision[0]));
        moveFileDrafts(adapter.id, from, to);
      } catch (e) {
        setError(
          `The file moved, but the drafts kept their original names. Save them before closing Pipeline. ${workbenchErrorMessage(e)}`,
        );
        return null;
      }
      // React may defer the render that cancels the old draft's pending write.
      if (retainTimer.current !== null) clearTimeout(retainTimer.current);
      const moved = Object.keys(latest.current).flatMap((path) => {
        const next = movedPath(path, from, to);
        return next ? [[path, next] as const] : [];
      });
      recent.current = recent.current.map((p) => movedPath(p, from, to) ?? p);
      commit((old) => {
        const next = pathIndex(old);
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
    [adapter.id, commit, setError],
  );
  /** Drop a file that left the project, unless it holds unsaved text. */
  const forget = useCallback(
    (path: string) => {
      const buffer = latest.current[path];
      if (!buffer || isDirty(buffer)) return false;
      release(buffer.file);
      recent.current = recent.current.filter((p) => p !== path);
      commit((old) => {
        const next = pathIndex(old);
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
    saveAsNew,
    noteMissing,
    compareWithCurrent,
    remap,
    forget,
    release,
  };
}
