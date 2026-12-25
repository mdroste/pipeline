import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type Dispatch,
  type SetStateAction,
} from "react";
import { reviewCollectionClient } from "../lib/reviewCollectionClient";
import type { Project } from "../lib/reviewCollectionTypes";
import { workbenchErrorMessage } from "../lib/workbenchError";

/** A failure shown above the collection: what failed, why, and a retry. */
export interface PageError {
  lead: string;
  detail?: string;
  retry?: () => void;
}

/** The chosen review collection's name and description while they are edited,
 *  saved after a pause in typing or on request. */
export function useProjectDetailsAutosave({
  selected,
  setProjects,
  setError,
}: {
  selected: Project | null;
  setProjects: Dispatch<SetStateAction<Project[]>>;
  setError: (error: PageError | null) => void;
}) {
  const [editName, setEditName] = useState("");
  const [editDescription, setEditDescription] = useState("");
  const draftProjectId = useRef<string | null>(null);
  const saveInFlight = useRef<Promise<boolean> | null>(null);
  const detailsTimer = useRef<number | null>(null);
  const [savingDetails, setSavingDetails] = useState(false);
  const [detailsStatus, setDetailsStatus] = useState<
    "saved" | "saving" | "unsaved" | "failed"
  >("saved");

  const detailsDirty =
    Boolean(selected) &&
    draftProjectId.current === selected?.id &&
    (editName !== selected?.name || editDescription !== selected?.description);
  const detailsRef = useRef({ selected, editName, editDescription });
  detailsRef.current = { selected, editName, editDescription };
  useEffect(() => {
    draftProjectId.current = selected?.id ?? null;
    setEditName(selected?.name ?? "");
    setEditDescription(selected?.description ?? "");
    setDetailsStatus("saved");
  }, [selected?.id]);

  // Autosave, explicit Save, collection switching, and route leaving share one
  // write. Edits made during a write are drained in order before leaving.
  const saveDetails = useCallback((): Promise<boolean> => {
    if (detailsTimer.current !== null)
      window.clearTimeout(detailsTimer.current);
    detailsTimer.current = null;
    if (saveInFlight.current) return saveInFlight.current;
    const save = async () => {
      setSavingDetails(true);
      try {
        for (;;) {
          const draft = detailsRef.current;
          const record = draft.selected;
          if (!record || draftProjectId.current !== record.id) return true;
          if (
            draft.editName === record.name &&
            draft.editDescription === record.description
          )
            return true;
          if (!draft.editName.trim()) {
            setDetailsStatus("failed");
            setError({
              lead: "Couldn't save the collection.",
              detail: "Enter a collection name. Your changes have been kept.",
            });
            return false;
          }
          setDetailsStatus("saving");
          setError(null);
          const updated = await reviewCollectionClient.update({
            id: record.id,
            name: draft.editName,
            description: draft.editDescription,
          });
          setProjects((current) =>
            current.map((project) =>
              project.id === updated.id ? updated : project,
            ),
          );
          const latest = detailsRef.current;
          if (latest.selected?.id !== record.id) return false;
          // Accept normalization only if the user has not edited that field
          // since this write began. Never replace a newer draft with a response.
          const name =
            latest.editName === draft.editName ? updated.name : latest.editName;
          const description =
            latest.editDescription === draft.editDescription
              ? updated.description
              : latest.editDescription;
          detailsRef.current = {
            selected: updated,
            editName: name,
            editDescription: description,
          };
          setEditName(name);
          setEditDescription(description);
          setDetailsStatus(
            name === updated.name && description === updated.description
              ? "saved"
              : "unsaved",
          );
        }
      } catch (caught) {
        setDetailsStatus("failed");
        setError({
          lead: "Couldn't save the collection.",
          detail: `${workbenchErrorMessage(caught)} Your changes have been kept.`,
          retry: () => void saveDetails(),
        });
        return false;
      } finally {
        setSavingDetails(false);
      }
    };
    const operation = save();
    saveInFlight.current = operation;
    void operation.finally(() => {
      if (saveInFlight.current === operation) saveInFlight.current = null;
    });
    return operation;
  }, [setProjects, setError]);

  useEffect(() => {
    if (draftProjectId.current !== selected?.id || !detailsDirty) return;
    setDetailsStatus("unsaved");
    detailsTimer.current = window.setTimeout(() => {
      void saveDetails();
    }, 700);
    return () => {
      if (detailsTimer.current !== null)
        window.clearTimeout(detailsTimer.current);
    };
    // A failed save waits for an edit or explicit retry, not an automatic loop.
  }, [editName, editDescription, selected?.id, saveDetails]);
  return {
    editName,
    setEditName,
    editDescription,
    setEditDescription,
    detailsDirty,
    savingDetails,
    detailsStatus,
    saveDetails,
  };
}
