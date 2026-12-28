// Loads a report's notes, saves each edit after a short pause, and reports
// failures with a way to retry. Writes are serialized per report through
// findingNotes, so a note survives the table unmounting mid-save.
import { useCallback, useEffect, useRef, useState } from "react";
import {
  enqueueSave,
  parseNotes,
  openNotes,
  type Annotation,
  type Annotations,
  type Verdict,
} from "./findingNotes";
import {
  forgetReportDraft,
  observeDecisions,
  publishDecisions,
  reportDraft,
  type DecisionBase,
} from "../../lib/reportDraftRecovery";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export interface NotesError {
  operation: "load" | "save" | "export";
  message: string;
}

/** `notes` with one entry replaced. An entry that says nothing goes, so a
 *  report nobody decided anything on is not kept from automatic cleanup. */
function withNote(
  notes: Annotations,
  id: string,
  entry: Annotation,
): Annotations {
  const next = { ...notes, [id]: entry };
  if (!Object.values(entry).some(Boolean)) delete next[id];
  return next;
}

export default function useFindingNotes(runId: string | null) {
  const [annotations, setAnnotations] = useState<Annotations>({});
  const [loaded, setLoaded] = useState(!runId);
  const [savedAt, setSavedAt] = useState<Date | null>(null);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [error, setError] = useState<NotesError | null>(null);
  // The newest annotations, which can be ahead of the ones on screen: a report
  // that is going away saves this, with what a field handed over last.
  const annotationsRef = useRef<Annotations>({});
  const baseRef = useRef<DecisionBase>({ text: "{}" });
  const loadedRunRef = useRef<string | null>(null);
  const dirtyRunRef = useRef<string | null>(null);
  const loadVersionRef = useRef(0);
  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Findings and Edits can stay mounted together. Let the next change in
  // either tab start from the same revision, with only its author writing it.
  useEffect(() => {
    if (!runId) return;
    return observeDecisions((changed) => {
      if (changed !== runId || loadedRunRef.current !== runId) return;
      const draft = reportDraft(runId);
      if (draft?.value === annotationsRef.current) return;
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      dirtyRunRef.current = null;
      if (!draft) {
        setLoadAttempt((attempt) => attempt + 1);
        return;
      }
      baseRef.current = draft.base;
      annotationsRef.current = draft.value as Annotations;
      setAnnotations(annotationsRef.current);
    });
  }, [runId]);

  // Load saved notes for this run.
  useEffect(() => {
    const version = ++loadVersionRef.current;
    loadedRunRef.current = null;
    dirtyRunRef.current = null;
    annotationsRef.current = {};
    setAnnotations({});
    setSavedAt(null);
    setLoaded(false);
    setError(null);
    if (!runId) {
      setLoaded(true);
      return;
    }
    openNotes(runId)
      .then(({ text, recovered, base, value }) => {
        if (loadVersionRef.current !== version) return;
        try {
          const notes = value ?? parseNotes(text);
          baseRef.current = base ?? { text };
          annotationsRef.current = notes;
          setAnnotations(notes);
          loadedRunRef.current = runId;
          setLoaded(true);
          setError(
            recovered
              ? {
                  operation: "save",
                  message: "Recovered unsaved notes. Retry to save them.",
                }
              : null,
          );
        } catch (failure) {
          setError({
            operation: "load",
            message: workbenchErrorMessage(failure),
          });
        }
      })
      .catch((failure) => {
        if (loadVersionRef.current !== version) return;
        setError({
          operation: "load",
          message: workbenchErrorMessage(failure),
        });
      });
    return () => {
      if (loadVersionRef.current === version) loadVersionRef.current++;
      loadedRunRef.current = null;
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      if (dirtyRunRef.current === runId) {
        enqueueSave(runId, annotationsRef.current, baseRef.current);
        dirtyRunRef.current = null;
      }
    };
  }, [runId, loadAttempt]);

  const save = useCallback(
    (value: Annotations) => {
      if (!runId) return;
      enqueueSave(runId, value, baseRef.current)
        .then(() => {
          if (runId !== loadedRunRef.current) return;
          setError(null);
          if (annotationsRef.current === value) {
            dirtyRunRef.current = null;
            setSavedAt(new Date());
          }
        })
        .catch((failure) => {
          if (runId === loadedRunRef.current)
            setError({
              operation: "save",
              message: workbenchErrorMessage(failure),
            });
        });
    },
    [runId],
  );

  // Debounced, serialized persistence after a user edit.
  useEffect(() => {
    if (
      !runId ||
      loadedRunRef.current !== runId ||
      dirtyRunRef.current !== runId
    )
      return;
    if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    saveTimerRef.current = setTimeout(() => save(annotations), 600);
    return () => {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    };
  }, [annotations, runId, save]);

  // Stable for the memoized rows, as are the changes below: it reads only
  // `runId`, refs and setters.
  const change = useCallback(
    (update: (prev: Annotations) => Annotations) => {
      if (runId && loadedRunRef.current !== runId) return;
      if (runId) dirtyRunRef.current = runId;
      annotationsRef.current = update(annotationsRef.current);
      if (runId)
        publishDecisions(runId, annotationsRef.current, baseRef.current);
      setAnnotations(annotationsRef.current);
    },
    [runId],
  );

  const setNote = useCallback(
    (id: string, note: string) =>
      change((prev) =>
        withNote(prev, id, {
          ...prev[id],
          status: prev[id]?.status ?? "",
          note,
        }),
      ),
    [change],
  );

  /** Record decisions on several findings or edits as one change. */
  const setVerdicts = useCallback(
    (verdicts: ReadonlyMap<string, Verdict>) =>
      change((prev) => {
        let next = prev;
        for (const [id, status] of verdicts)
          next = withNote(next, id, { status, note: prev[id]?.note ?? "" });
        return next;
      }),
    [change],
  );

  /** Record what the author put in one edit's place. */
  const setChoice = useCallback(
    (id: string, choice: Omit<Annotation, "note">) =>
      change((prev) =>
        withNote(prev, id, { ...choice, note: prev[id]?.note ?? "" }),
      ),
    [change],
  );

  const retry = () => {
    if (!runId || !error) return;
    if (error.operation === "load") setLoadAttempt((attempt) => attempt + 1);
    else if (error.operation === "save") save(annotationsRef.current);
  };

  /** Drop the unsaved notes this window holds and read the saved ones. */
  const discardAndReload = () => {
    if (!runId || loadedRunRef.current !== runId) return;
    if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    dirtyRunRef.current = null;
    if (reportDraft(runId)?.base === baseRef.current)
      forgetReportDraft(runId, true);
    setLoadAttempt((attempt) => attempt + 1);
  };

  return {
    annotations,
    loaded,
    savedAt,
    error,
    setError,
    setNote,
    setVerdicts,
    setChoice,
    retry,
    discardAndReload,
    /** Whether the notes shown belong to this run, for a confirm dialog. */
    isCurrent: () =>
      !!runId &&
      loadedRunRef.current === runId &&
      annotationsRef.current === annotations,
  };
}
