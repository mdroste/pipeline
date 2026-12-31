/** Owns draft identity, persistence, external changes and save/discard races.
 * Build and PDF navigation call document intents; they never mutate draft refs. */
import {
  useMemo,
  useState,
  useRef,
  useEffect,
  useLayoutEffect,
  useCallback,
} from "react";
import {
  legacyManuscriptDraft,
  legacyManuscriptPaths,
  manuscriptDraftStorage,
} from "../../lib/manuscriptDraftStorage";
import {
  listFileDraftPaths,
  readFileDraft,
  writeFileDraft,
  publishFileDraft,
  subscribeFileDrafts,
  subscribeFileMoves,
  projectFileScope,
  removeFileDraft,
  type SharedFileDraft,
} from "../../lib/sharedFileDrafts";
import { movedPath } from "../../lib/fileTree";
import { couldnt, workbenchErrorMessage } from "../../lib/workbenchError";
import { useDraftFlush } from "../../hooks/useDraftFlush";
import { studioClient } from "../../lib/studioClient";
import type { EditorFile } from "../../lib/studioTypes";
import { textBase64 } from "../../lib/textBase64";
import { confirmDiscard } from "../confirmDiscard";
import {
  alreadyExists,
  askNewFilePath,
  hasOwnDraft,
  isFileMissing,
  MISSING_FILE,
} from "../file-workspace/draftOfMissingFile";
import type { StudioProps } from "./shared";
import type { useStudioAction } from "./useStudioAction";
type Options = Pick<
  StudioProps,
  "workspaceId" | "documentId" | "active" | "onRefresh"
> &
  Pick<ReturnType<typeof useStudioAction>, "run" | "setError"> & {
    reopened: number;
    onOpen: () => void;
    onCompare: () => void;
  };
export function useManuscriptDocument({
  workspaceId,
  documentId,
  active,
  onRefresh,
  reopened,
  run,
  setError,
  onOpen,
  onCompare,
}: Options) {
  const draftStorage = manuscriptDraftStorage(workspaceId, documentId);
  const [initialDraft] = useState(() => draftStorage.initial());
  const cached = useRef(initialDraft);
  const [path, setPath] = useState(
    cached.current?.file.path ?? draftStorage.location().path ?? "",
  );
  const [checkpoint, setCheckpoint] = useState(
    cached.current?.file.checkpointId ??
      draftStorage.location().checkpointId ??
      "",
  );
  const [file, setFile] = useState<EditorFile | null>(null);
  const [draft, setDraft] = useState("");
  const [recoveredDraft, setRecoveredDraft] = useState<string | null>(null);
  /** The file a recovered draft is stored under, which a rename leaves behind. */
  const recoveredFile = useRef<EditorFile | null>(null);
  const draftOwner = useRef({});
  const pendingOpen = useRef<(() => void) | null>(null);
  const activeSubscription = useRef<(() => void) | null>(null);
  // How the file on disk relates to the text the open draft started from.
  const [fileState, setFileState] = useState<
    "current" | "changed" | "compared" | "missing"
  >("current");
  const [notice, setNotice] = useState(
    cached.current
      ? "An unsaved draft is retained. Load its file to restore it."
      : "",
  );
  const dirty = file !== null && draft !== file.content;
  const draftState = useRef({ file, draft });
  draftState.current = { file, draft };
  const share = (opened: EditorFile, text: string, persist = true) =>
    (persist ? writeFileDraft : publishFileDraft)(
      projectFileScope(workspaceId, opened.checkpointId),
      {
        file: { path: opened.path, hash: opened.hash, text: opened.content },
        draft: text,
      },
      draftOwner.current,
    );
  // Switch this listener with draftState itself. Waiting for React to render
  // the new checkpoint would leave the previous copy listening on its behalf.
  const followDraft = useCallback(
    (copy: string | null) => {
      activeSubscription.current?.();
      const stopDrafts = subscribeFileDrafts(
        projectFileScope(workspaceId, copy),
        (value, source) => {
          const current = draftState.current.file;
          if (
            !current ||
            current.checkpointId !== copy ||
            source === draftOwner.current ||
            current.path !== value.file.path
          )
            return;
          const next = {
            file: {
              ...current,
              hash: value.file.hash,
              content: value.file.text,
            },
            draft: value.draft,
          };
          draftState.current = next;
          setFile(next.file);
          setDraft(next.draft);
          // Files read or wrote the file, so this draft starts from it now.
          if (next.file.hash !== current.hash) setFileState("current");
        },
      );
      // Files renamed or moved the open file, and its draft with it.
      const stopMoves = subscribeFileMoves(
        projectFileScope(workspaceId, copy),
        (from, to) => {
          const { file: opened, draft: text } = draftState.current;
          const target = opened && movedPath(opened.path, from, to);
          if (!target || opened.checkpointId !== copy) return;
          const file = { ...opened, path: target };
          draftState.current = { file, draft: text };
          setFile(file);
          setPath(target);
          setFileState((old) => (old === "missing" ? "current" : old));
          setNotice((old) => (old === MISSING_FILE ? "" : old));
        },
      );
      activeSubscription.current = () => {
        stopDrafts();
        stopMoves();
      };
    },
    [workspaceId],
  );
  useLayoutEffect(() => {
    followDraft(draftState.current.file?.checkpointId ?? null);
    return () => {
      activeSubscription.current?.();
      activeSubscription.current = null;
      pendingOpen.current?.();
      pendingOpen.current = null;
    };
  }, [followDraft]);
  const editDraft = (text: string) => {
    const current = draftState.current.file;
    draftState.current = { file: current, draft: text };
    setDraft(text);
    if (current) share(current, text, false);
  };
  const persistDraft = () => {
    const current = draftState.current;
    try {
      if (current.file) {
        share(current.file, current.draft);
        draftStorage.saveLocation(current.file);
      }
    } catch {
      if (!current.file || current.draft === current.file.content) return true;
      setError(
        "Draft storage is full. Keep this editor open until the file is saved.",
      );
      return false;
    }
    return true;
  };
  useEffect(() => {
    const timer = setTimeout(persistDraft, 300);
    return () => clearTimeout(timer);
  }, [file, draft]);
  useDraftFlush(persistDraft);
  /** Keep the open draft so it returns when this file is opened again. */
  const stashDraft = () => {
    if (!persistDraft())
      throw new Error("Save your draft before opening another file.");
  };
  const openFile = async (target: string, inCopy: string) => {
    if (!activeSubscription.current) return;
    onOpen();
    pendingOpen.current?.();
    const scope = projectFileScope(workspaceId, inCopy);
    // Files may edit or save the target before this editor has subscribed to
    // it. A save clears the recovery entry, so remember the new base as well.
    const changes: { clean?: SharedFileDraft } = {};
    const stop = subscribeFileDrafts(scope, (value) => {
      if (value.file.path === target)
        changes.clean = value.draft === value.file.text ? value : undefined;
    });
    pendingOpen.current = stop;
    let result: EditorFile | undefined;
    let failure: unknown;
    try {
      result = await studioClient.editor(workspaceId, target, inCopy || null);
    } catch (cause) {
      failure = cause;
    }
    if (pendingOpen.current !== stop) return;
    stop();
    pendingOpen.current = null;
    const legacy = draftStorage.readFile(inCopy, target) ?? cached.current;
    const shared = readFileDraft(scope, target) ?? changes.clean;
    let gone = false;
    let next: EditorFile;
    if (shared && shared.draft === shared.file.text) {
      const { hash, text } = shared.file;
      next = {
        path: target,
        checkpointId: inCopy || null,
        hash,
        content: text,
      };
    } else if (result) {
      next = result;
    } else {
      // The file went while its draft was closed. The draft still opens.
      const checkpointId = inCopy || null;
      const kept =
        legacy?.file.path === target &&
        legacy.file.checkpointId === checkpointId
          ? { hash: legacy.file.hash, content: legacy.file.content }
          : null;
      const base = shared
        ? { hash: shared.file.hash, content: shared.file.text }
        : kept;
      if (!isFileMissing(failure) || !base) throw failure;
      gone = true;
      next = { path: target, checkpointId, ...base };
    }
    const retained = shared
      ? {
          file: { ...next, hash: shared.file.hash, content: shared.file.text },
          draft: shared.draft,
        }
      : legacy;
    const recovered =
      shared &&
      legacy?.file.path === next.path &&
      legacy.file.checkpointId === next.checkpointId &&
      legacy.draft !== shared.draft
        ? legacy
        : null;
    recoveredFile.current = recovered?.file ?? null;
    setRecoveredDraft(recovered?.draft ?? null);
    setPath(next.path);
    setCheckpoint(next.checkpointId ?? "");
    if (
      retained?.file.path === next.path &&
      retained.file.checkpointId === next.checkpointId
    ) {
      setFile(retained.file);
      setDraft(retained.draft);
      setFileState(
        gone
          ? "missing"
          : retained.file.hash === next.hash
            ? "current"
            : "changed",
      );
      setNotice(
        retained.draft === retained.file.content
          ? ""
          : "Restored unsaved draft",
      );
    } else {
      setFile(next);
      setDraft(next.content);
      setFileState("current");
      setNotice("");
    }
    const restored =
      retained?.file.path === next.path &&
      retained.file.checkpointId === next.checkpointId
        ? retained
        : { file: next, draft: next.content };
    draftState.current = restored;
    followDraft(restored.file.checkpointId);
    share(restored.file, restored.draft);
    // Migrate a matching legacy draft once; a differing legacy copy stays recoverable.
    if (legacy?.draft === restored.draft) {
      draftStorage.forget(next);
    }
  };
  /** Whether edit copy `copy` holds an unsaved draft of `target`. */
  const hasDraftIn = (copy: string, target: string) => {
    try {
      return (
        readFileDraft(projectFileScope(workspaceId, copy), target) !== null
      );
    } catch {
      return false;
    }
  };
  const forgetDraft = () => {
    cached.current = null;
    try {
      draftStorage.forget(recoveredFile.current ?? file);
      recoveredFile.current = null;
    } catch {
      /* Current draft is still discarded. */
    }
  };
  /** Notes that the open file is gone when that is why `cause` happened. */
  const noteMissing = (cause: unknown, opened: EditorFile) => {
    if (!isFileMissing(cause)) return false;
    if (draftState.current.file === opened) {
      setFileState("missing");
      setNotice(MISSING_FILE);
    }
    return true;
  };
  // A confirmation applies to the text and file the user saw. Never clear
  // retained text until the replacement has arrived and both still match.
  const discard = async (reload = false) => {
    const { file: opened, draft: confirmed } = draftState.current;
    if (
      !opened ||
      !(await confirmDiscard(
        opened.path,
        !reload && fileState === "missing"
          ? "The file was moved or deleted, so this text can’t be brought back."
          : undefined,
      ))
    )
      return;
    await run(async () => {
      const unchanged = () =>
        draftState.current.file === opened &&
        draftState.current.draft === confirmed;
      if (!unchanged()) return;
      let current: EditorFile;
      try {
        current = await studioClient.editor(
          workspaceId,
          opened.path,
          opened.checkpointId,
        );
      } catch (cause) {
        if (!noteMissing(cause, opened)) throw cause;
        // Reload promised the file in place of the draft, so the draft stays.
        if (reload || !unchanged()) return;
        forgetDraft();
        share(opened, opened.content);
        draftState.current = { file: null, draft: "" };
        setFile(null);
        setDraft("");
        setPath("");
        setFileState("current");
        setNotice("Draft discarded");
        return;
      }
      if (!unchanged()) return;
      forgetDraft();
      setFile(current);
      setDraft(current.content);
      draftState.current = { file: current, draft: current.content };
      share(current, current.content);
      setFileState("current");
      setNotice(reload ? "Reloaded from the project" : "Draft discarded");
    });
  };
  const load = () =>
    dirty
      ? discard(true)
      : run(async () => {
          await openFile(path, checkpoint);
          setNotice((old) => old || "Reloaded from the project");
        });
  const switchFile = (target: string, inCopy = checkpoint) =>
    run(async () => {
      stashDraft();
      await openFile(target, inCopy);
    });
  /** Notice a file that changed while this retained editor kept its text. A
   * clean editor follows the file; a draft stays, and Compare can adopt it. */
  const checkFile = async () => {
    const opened = draftState.current.file;
    if (!opened) return;
    const current = await studioClient
      .editor(workspaceId, opened.path, opened.checkpointId)
      .catch((cause) => {
        noteMissing(cause, opened);
        return null;
      });
    // Typing can land during that read, and a save or another file replaces
    // the record, so decide from the editor as it is now.
    const now = draftState.current;
    if (!current || now.file !== opened) return;
    if (current.hash === opened.hash) {
      setFileState((old) =>
        old === "changed" || old === "missing" ? "current" : old,
      );
      setNotice((old) => (old === MISSING_FILE ? "" : old));
    } else if (now.draft !== opened.content) {
      setFileState("changed");
    } else {
      setFile(current);
      setDraft(current.content);
      setFileState("current");
      setNotice("Updated from the project");
    }
  };
  const latestCheck = useRef(checkFile);
  latestCheck.current = checkFile;
  useEffect(() => {
    if (active === false) return;
    if (reopened) void latestCheck.current();
    const focus = () => void latestCheck.current();
    window.addEventListener("focus", focus);
    return () => window.removeEventListener("focus", focus);
  }, [active, reopened]);
  /** Adopt the current file as the base, so Changes shows the draft against it
   * and Save can replace it. */
  const compare = () =>
    run(async () => {
      if (!file) return;
      try {
        setFile(
          await studioClient.editor(workspaceId, file.path, file.checkpointId),
        );
      } catch (cause) {
        if (noteMissing(cause, file)) return;
        throw cause;
      }
      setFileState("compared");
      onCompare();
    });
  const saveCurrent = async () => {
    if (!file) return true;
    let response: { hash: string };
    try {
      response = await studioClient.mutate(workspaceId, {
        action: "saveText",
        checkpointId: file.checkpointId,
        path: file.path,
        expectedHash: file.hash,
        content: draft,
      });
    } catch (e) {
      if (noteMissing(e, file)) return false;
      // A conflict is a newer file, or a save refused while a response runs.
      if ((e as { code?: unknown } | null)?.code !== "storage_conflict")
        throw e;
      let current: EditorFile;
      try {
        current = await studioClient.editor(
          workspaceId,
          file.path,
          file.checkpointId,
        );
      } catch (cause) {
        if (noteMissing(cause, file)) return false;
        throw cause;
      }
      if (current.hash === file.hash) throw e;
      setFileState("changed");
      return false;
    }
    const current = draftState.current;
    const saved = { ...file, content: draft, hash: response.hash };
    if (
      current.file?.path === file.path &&
      current.file.checkpointId === file.checkpointId
    ) {
      setFile(saved);
      draftState.current = { file: saved, draft: current.draft };
      share(saved, current.draft);
    }
    setFileState("current");
    if (recoveredDraft === null) forgetDraft();
    setNotice("Saved. Rebuild the manuscript to check the updated files.");
    await onRefresh();
    return true;
  };
  const save = () => run(saveCurrent);
  /** Saves the draft of a file that is gone as a new file. The draft stays under
   * its old path until the new file holds it. */
  const saveAsNew = async () => {
    const opened = draftState.current.file;
    if (!opened) return;
    let target: string | null;
    try {
      target = await askNewFilePath(opened.path);
    } catch (cause) {
      return setError(workbenchErrorMessage(cause));
    }
    if (target === null) return;
    const to = target;
    await run(async () => {
      const { file: current, draft: text } = draftState.current;
      if (current !== opened) return;
      const scope = projectFileScope(workspaceId, opened.checkpointId);
      if (to !== opened.path && listFileDraftPaths(scope).includes(to))
        throw new Error(hasOwnDraft(to));
      let created: { hash: string };
      try {
        created = await studioClient.mutate(workspaceId, {
          action: "createFile",
          checkpointId: opened.checkpointId,
          path: to,
          base64: textBase64(text),
        });
      } catch (cause) {
        const taken = await studioClient
          .editor(workspaceId, to, opened.checkpointId)
          .catch(() => null);
        if (!taken) {
          const { message } = (cause ?? {}) as { message?: unknown };
          throw new Error(couldnt(`save ${to}`, { message }));
        }
        // The file came back at its own path, so this is an ordinary save, which
        // never replaces a version the draft didn't start from.
        if (to === opened.path)
          return taken.hash === opened.hash ? saveCurrent() : checkFile();
        throw new Error(alreadyExists(to));
      }
      const saved = {
        path: to,
        checkpointId: opened.checkpointId,
        hash: created.hash,
        content: text,
      };
      const latest = draftState.current;
      if (latest.file !== opened) return;
      draftState.current = { file: saved, draft: latest.draft };
      setPath(to);
      setFile(saved);
      setFileState("current");
      share(saved, latest.draft);
      // Only now is the draft under the old path a second copy.
      if (to !== opened.path) removeFileDraft(scope, opened.path);
      if (recoveredDraft === null) forgetDraft();
      setNotice(`Saved as ${to}.`);
      await onRefresh();
    });
  };
  /** Files here with a draft kept, so one whose file is gone can be reopened.
   * Drafts made in Files are listed on the return from there. */
  const draftPaths = useMemo(() => {
    try {
      return [
        ...listFileDraftPaths(projectFileScope(workspaceId, checkpoint)),
        ...legacyManuscriptPaths(workspaceId, checkpoint).filter(
          (kept) => legacyManuscriptDraft(workspaceId, checkpoint, kept).value,
        ),
      ];
    } catch {
      return [];
    }
  }, [workspaceId, checkpoint, file?.path, reopened]);
  return {
    path,
    setPath,
    checkpoint,
    setCheckpoint,
    file,
    draft,
    recoveredDraft,
    setRecoveredDraft,
    fileState,
    notice,
    setNotice,
    dirty,
    editDraft,
    stashDraft,
    openFile,
    forgetDraft,
    discard,
    load,
    switchFile,
    compare,
    saveCurrent,
    save,
    saveAsNew,
    draftPaths,
    /** A draft saved before shared drafts, kept with its file and copy. */
    hasLegacyDraft: Boolean(cached.current),
    hasDraftIn,
  };
}
