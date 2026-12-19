import { useCallback, useEffect, useRef, useState } from "react";
import { coalescedRefresh } from "../../lib/coalescedRefresh";
import type { Dispatch, SetStateAction } from "react";
import { confirmDialog, notify } from "../DialogService";
import { reviewCollectionClient } from "../../lib/reviewCollectionClient";
import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import type { Project } from "../../lib/reviewCollectionTypes";
import type {
  RunSummary,
  RunsDiskUsage,
  TrashedRun,
} from "../../lib/reviewTypes";

/** A failure on the page: "Couldn't …" plus the reason, and the action
 *  that repeats it when there is one. */
export interface HistoryError {
  text: string;
  retry?: () => void;
}

/** "Couldn't <what>." followed by the plain reason. */
export function historyError(
  what: string,
  cause: unknown,
  retry?: () => void,
): HistoryError {
  return { text: `Couldn’t ${what}. ${workbenchErrorMessage(cause)}`, retry };
}

export function useHistoryData(
  setCompareIds: Dispatch<SetStateAction<string[]>>,
) {
  const [runs, setRuns] = useState<RunSummary[]>([]);
  const [projects, setProjects] = useState<Project[]>([]);
  const [usage, setUsage] = useState<RunsDiskUsage | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<HistoryError | null>(null);
  const [trashedRuns, setTrashedRuns] = useState<TrashedRun[]>([]);
  const [trashLoading, setTrashLoading] = useState(false);
  const refreshRequestRef = useRef(0);
  const metadataRef = useRef<(() => void) | null>(null);
  useEffect(() => {
    const storage = coalescedRefresh(
      () => reviewHistoryClient.usage(),
      setUsage,
    );
    const collections = coalescedRefresh(
      () => reviewCollectionClient.list(),
      // A project's Revision list is not a collection to filter by.
      (value) =>
        setProjects(value.projects.filter((project) => !project.revision_list)),
    );
    metadataRef.current = () => {
      void storage.refresh();
      void collections.refresh();
    };
    return () => {
      storage.dispose();
      collections.dispose();
      metadataRef.current = null;
    };
  }, []);

  const refresh = useCallback(async () => {
    const request = ++refreshRequestRef.current;
    setLoading(true);
    // Storage accounting can walk thousands of artifacts on a slow volume.
    // Neither it nor collection metadata gates the run rows. Keep last-known
    // values on failure and ignore responses from superseded refreshes.
    metadataRef.current?.();
    try {
      const nextRuns = await reviewHistoryClient.list();
      if (request !== refreshRequestRef.current) return;
      setRuns(nextRuns);
      // A report that left the list cannot be compared, and its row is gone.
      setCompareIds((prev) =>
        prev.filter((id) => nextRuns.some((run) => run.run_id === id)),
      );
      setError(null);
    } catch (e) {
      if (request === refreshRequestRef.current) {
        setError(historyError("load review history", e, () => void refresh()));
      }
    } finally {
      if (request === refreshRequestRef.current) setLoading(false);
    }
  }, [setCompareIds]);

  const refreshTrash = useCallback(async () => {
    setTrashLoading(true);
    try {
      setTrashedRuns(await reviewHistoryClient.trashed());
    } catch (e) {
      setError(historyError("load Trash", e, () => void refreshTrash()));
    } finally {
      setTrashLoading(false);
    }
  }, []);

  const restoreRun = async (run: TrashedRun) => {
    try {
      await reviewHistoryClient.restore({ runId: run.run_id });
      notify("Report restored to History.", "success");
      await Promise.all([refresh(), refreshTrash()]);
    } catch (e) {
      setError(
        historyError("restore the report", e, () => void restoreRun(run)),
      );
    }
  };

  const permanentlyDeleteRun = async (run: TrashedRun) => {
    const label = run.title || run.input_name || run.run_id;
    if (
      !(await confirmDialog(
        `“${label}” and all its files will be deleted. This can’t be undone.`,
        {
          title: `Permanently delete “${label}”?`,
          confirmLabel: "Delete permanently",
          destructive: true,
        },
      ))
    )
      return;
    try {
      await reviewHistoryClient.remove({ runId: run.run_id });
      notify("Report permanently deleted.", "success");
      await refreshTrash();
    } catch (e) {
      setError(historyError("delete the report", e));
    }
  };

  return {
    runs,
    projects,
    usage,
    loading,
    error,
    setError,
    refresh,
    refreshRequestRef,
    trashedRuns,
    trashLoading,
    refreshTrash,
    restoreRun,
    permanentlyDeleteRun,
  };
}
