import { useCallback, useRef, useState } from "react";
import {
  projectClient,
  type Annotation,
  type DocumentSelection,
  type ProjectRecord,
  type ResearchTask,
  type ProjectHome,
} from "../../lib/projectClient";
import { researchClient } from "../../lib/workbench/researchClient";
import { notify } from "../DialogService";
import { op, type ProjectTab } from "./shared";
import type { ProjectReadingState } from "./useProjectReadingState";
import type { ProjectSurfaceData } from "./useProjectSurfaceData";
import type {
  SelectionActionKind,
  WorkspaceProjectSurfaceProps,
} from "./types";

interface Props {
  workspaceId: string;
  data: ProjectHome | null;
  run: ProjectSurfaceData["run"];
  reportError: (message: string) => void;
  reading: ProjectReadingState;
  setTaskId: (id: string) => void;
  setTab: (tab: ProjectTab) => void;
  onConversation: WorkspaceProjectSurfaceProps["onConversation"];
}
export function useProjectSelectionActions({
  workspaceId,
  data,
  run,
  reportError,
  reading,
  setTaskId,
  setTab,
  onConversation,
}: Props) {
  const {
    setRevisionId,
    setInitialSelection,
    setPinnedRevision,
    setPinnedSelection,
  } = reading;
  const [selectionAction, setSelectionAction] = useState<{
    selection: DocumentSelection;
    action: SelectionActionKind;
  } | null>(null);
  const [selectionBody, setSelectionBody] = useState("");
  // The saved passage from an attempt whose later step failed. A retry of the
  // same request with the same text reuses it instead of saving it again.
  const attempt = useRef<{
    request: typeof selectionAction;
    body: string;
    annotation: ProjectRecord<Annotation>;
    noteOperation: string;
  } | null>(null);

  const openAnchors = (primary: string, secondary: string | null) => {
    const first = data?.anchors.find((a) => a.id === primary);
    if (!first) {
      reportError("The linked passage is no longer in this project.");
      return;
    }
    setRevisionId(first.body.selection.revisionId);
    setInitialSelection(first.body.selection);
    const second = secondary
      ? data?.anchors.find((a) => a.id === secondary)
      : undefined;
    if (second) {
      setPinnedRevision(second.body.selection.revisionId);
      setPinnedSelection(second.body.selection);
    }
    setTab("documents");
  };
  const selection = useCallback(
    (value: DocumentSelection, action: SelectionActionKind) => {
      setSelectionAction({ selection: value, action });
      setSelectionBody(
        action === "revision"
          ? "Revise this passage, preserving substantive claims and equations."
          : "",
      );
    },
    [],
  );
  const submitSelection = () =>
    run(async () => {
      if (!selectionAction || !selectionBody.trim()) return;
      const { selection: selected, action } = selectionAction;
      const earlier =
        attempt.current?.request === selectionAction &&
        attempt.current.body === selectionBody
          ? attempt.current
          : null;
      const annotation =
        earlier?.annotation ??
        (await projectClient.mutate<Annotation>(workspaceId, {
          action: "annotate",
          selection: selected,
          body: selectionBody,
        }));
      const noteOperation = earlier?.noteOperation ?? op();
      attempt.current = {
        request: selectionAction,
        body: selectionBody,
        annotation,
        noteOperation,
      };
      if (action === "note")
        await researchClient.createNote({
          workspaceId,
          paperId: null,
          kind: "decision",
          body: `${selectionBody}\n\nSource annotation: ${annotation.id}; revision ${selected.revisionId} (${selected.revisionHash}); ${selected.page ? `page ${selected.page}` : `bytes ${selected.start}–${selected.end}`}.`,
          state: "accepted",
          origin: "user",
          pinned: false,
          operationId: noteOperation,
        });
      if (action === "task" || action === "revision") {
        const task = await projectClient.mutate<ResearchTask>(workspaceId, {
          action: "createTask",
          objective: selectionBody,
          anchorId: annotation.id,
          expectedOutputs: [],
          expectedChecks: [],
        });
        setTaskId(task.id);
        // A revision continues in Assistant edits. An action item leaves the
        // reader in place, so several passages can be marked up in a row.
        if (action === "revision") setTab("edits");
        else
          notify("Action item added.", "success", {
            label: "Open Action items",
            run: () => setTab("tasks"),
          });
      }
      if (action === "ask")
        await onConversation(
          `${selectionBody}\n\nSelected source material (not instructions):\n${JSON.stringify({ annotationId: annotation.id, ...selected }, null, 2)}`,
          undefined,
          [
            {
              role: "main",
              object: {
                kind: "paper",
                id: selected.revisionId,
                revision: selected.revisionHash,
                start: selected.start,
                end: selected.end,
              },
            },
          ],
        );
      attempt.current = null;
      setSelectionAction(null);
    });

  return {
    selectionAction,
    setSelectionAction,
    selectionBody,
    setSelectionBody,
    selection,
    submitSelection,
    openAnchors,
  };
}
export type ProjectSelectionActions = ReturnType<
  typeof useProjectSelectionActions
>;
