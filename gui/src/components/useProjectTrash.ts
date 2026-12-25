import { useEffect, useState } from "react";
import { reviewCollectionClient } from "../lib/reviewCollectionClient";
import type { TrashedProject } from "../lib/reviewCollectionTypes";
import { confirmDialog, notify } from "./DialogService";

/** Review collections in Trash: the list, restoring one and deleting one for
 *  good. */
export function useProjectTrash({
  refresh,
  saveProject,
  saveDetails,
  setSelectedId,
  setPending,
  setError,
  fail,
}: {
  /** Reads the collections again. */
  refresh: () => Promise<void>;
  /** Saves what is being edited; false means it could not be left. */
  saveProject: () => Promise<boolean>;
  saveDetails: () => Promise<boolean>;
  setSelectedId: (id: string) => void;
  setPending: (pending: boolean) => void;
  setError: (error: null) => void;
  fail: (lead: string, caught: unknown, retry?: () => void) => void;
}) {
  const [trashOpen, setTrashOpen] = useState(false);
  const [trashedProjects, setTrashedProjects] = useState<TrashedProject[]>([]);
  const [trashLoading, setTrashLoading] = useState(false);

  const refreshTrash = async () => {
    setTrashLoading(true);
    try {
      setTrashedProjects(await reviewCollectionClient.trashed());
    } catch (caught) {
      fail("Couldn't load Trash.", caught, () => void refreshTrash());
    } finally {
      setTrashLoading(false);
    }
  };

  useEffect(() => {
    if (trashOpen) void refreshTrash();
  }, [trashOpen]);

  const restoreProject = async (entry: TrashedProject) => {
    if (!(await saveProject())) return;
    setPending(true);
    setError(null);
    try {
      await reviewCollectionClient.restore({ id: entry.project.id });
      notify("Review collection restored.", "success");
      await Promise.all([refresh(), refreshTrash()]);
      setSelectedId(entry.project.id);
    } catch (caught) {
      fail("Couldn't restore the collection.", caught);
    } finally {
      setPending(false);
    }
  };

  const permanentlyDeleteProject = async (entry: TrashedProject) => {
    if (
      !(await confirmDialog(
        "The collection and its finding history are deleted. Its reports stay in your history. This can't be undone.",
        {
          title: `Permanently delete “${entry.project.name}”?`,
          confirmLabel: "Delete permanently",
          destructive: true,
        },
      ))
    )
      return;
    if (!(await saveDetails())) return;
    setPending(true);
    setError(null);
    try {
      await reviewCollectionClient.remove({
        id: entry.project.id,
      });
      notify("Review collection permanently deleted.", "success");
      await refreshTrash();
    } catch (caught) {
      fail("Couldn't delete the collection.", caught);
    } finally {
      setPending(false);
    }
  };

  return {
    trashOpen,
    setTrashOpen,
    trashedProjects,
    trashLoading,
    refreshTrash,
    restoreProject,
    permanentlyDeleteProject,
  };
}
