import "./ProjectDocuments.css";
import { addContextObject } from "../WorkspaceContextTray";
import ResearchReaderBoundary from "../ResearchReaderBoundary";
import { lazy, Suspense, useState } from "react";
import {
  projectClient,
  type Annotation,
  type DocumentSelection,
  type ProjectRecord,
} from "../../lib/projectClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { button, input, linkButton, muted, type SurfaceApi } from "./shared";
const DocumentReader = lazy(() => import("../WorkspaceDocumentReader"));

import DocumentControls from "./DocumentControls";
import type { SelectionActionKind } from "./types";

interface Props extends SurfaceApi {
  revisionId: string | null;
  setRevisionId: (id: string | null) => void;
  pinnedRevision: string | null;
  setPinnedRevision: (id: string | null) => void;
  initialSelection: DocumentSelection | undefined;
  setInitialSelection: (selection: DocumentSelection | undefined) => void;
  pinnedSelection: DocumentSelection | undefined;
  selectionAction: {
    selection: DocumentSelection;
    action: SelectionActionKind;
  } | null;
  selectionBody: string;
  setSelectionBody: (text: string) => void;
  onSelection: (
    selection: DocumentSelection,
    action: SelectionActionKind,
  ) => void;
  onSubmitSelection: () => void;
  onCancelSelection: () => void;
  onImport: () => void;
  onAddVersion: () => void;
}

const ACTION_TITLES: Record<SelectionActionKind, string> = {
  ask: "Question about this passage",
  note: "Note about this passage",
  task: "Action item for this passage",
  revision: "How should this passage change?",
};
const ACTION_BUTTONS: Record<SelectionActionKind, string> = {
  ask: "Open conversation",
  note: "Save note",
  task: "Add action item",
  revision: "Add action item",
};

export default function ProjectDocuments(props: Props) {
  const {
    data,
    workspaceId,
    saveSettings,
    reportError,
    revisionId,
    setRevisionId,
    pinnedRevision,
    setPinnedRevision,
    initialSelection,
    setInitialSelection,
    pinnedSelection,
    selectionAction,
    selectionBody,
    setSelectionBody,
    onSelection,
    onSubmitSelection,
    onCancelSelection,
    onImport,
    onAddVersion,
    openAnnotation,
  } = props;
  const [mapping, setMapping] = useState("");
  const versions = data.papers.filter((p) => p.revision);
  const annotations = data.anchors.filter(
    (a) => a.body.selection.revisionId === revisionId,
  );
  const savedLayout = data.settings.body.layout;
  const layout =
    savedLayout === "stacked"
      ? "stacked"
      : ["side-by-side", "revision"].includes(savedLayout)
        ? "side-by-side"
        : "auto";
  const checkMapping = (annotation: ProjectRecord<Annotation>) => {
    if (!revisionId) return;
    void projectClient
      .map(workspaceId, annotation.id, revisionId)
      .then((result) => setMapping(`${result.status}: ${result.explanation}`))
      .catch((e) => reportError(workbenchErrorMessage(e)));
  };
  return (
    <div className="project-document-reader flex min-h-0 flex-1 flex-col p-4">
      <DocumentControls
        data={data}
        workspaceId={workspaceId}
        revisionId={revisionId}
        run={props.run}
        reportError={reportError}
        onImport={onImport}
        onAddVersion={onAddVersion}
        onSelect={(id) => {
          setRevisionId(id);
          setInitialSelection(undefined);
        }}
      >
        <button
          className={button}
          disabled={!revisionId}
          onClick={() => {
            if (revisionId)
              void projectClient
                .read(workspaceId, revisionId)
                .then((view) =>
                  addContextObject(workspaceId, {
                    kind: "paper",
                    id: view.revision.id,
                    revision: view.revision.contentHash,
                  }),
                )
                .catch((e) => reportError(workbenchErrorMessage(e)));
          }}
        >
          Add to conversation
        </button>

        <button
          className={button}
          disabled={!revisionId && !pinnedRevision}
          onClick={() => setPinnedRevision(pinnedRevision ? null : revisionId)}
        >
          {pinnedRevision ? "Close comparison" : "Compare"}
        </button>
        {pinnedRevision && (
          <select
            aria-label="Comparison layout"
            value={layout}
            onChange={(e) => void saveSettings({ layout: e.target.value })}
            className="ui-input document-layout-choice"
          >
            <option value="auto">Layout: Auto</option>
            <option value="side-by-side">Layout: Side by side</option>
            <option value="stacked">Layout: Stacked</option>
          </select>
        )}
      </DocumentControls>
      {pinnedRevision && (
        <p className={`mb-2 ${muted}`}>
          The pinned document stays open while you choose another one above.
        </p>
      )}
      {/* Both readers can show the same revision, so each slot keeps its own
          key namespace; a shared key would orphan the old primary reader. */}
      <div
        className="project-document-panes"
        data-layout={pinnedRevision ? layout : "single"}
      >
        <Suspense fallback={<p className="p-6 text-sm">Loading reader…</p>}>
          {revisionId ? (
            <ResearchReaderBoundary key={`primary:${revisionId}`}>
              <DocumentReader
                key={`${revisionId}:${initialSelection?.start ?? ""}:${initialSelection?.page ?? ""}`}
                workspaceId={workspaceId}
                revisionId={revisionId}
                initialSelection={initialSelection}
                annotations={annotations}
                onSelection={onSelection}
                onError={reportError}
              />
            </ResearchReaderBoundary>
          ) : (
            <p className={`p-8 text-sm ${muted}`}>
              {versions.length
                ? "Choose a document above."
                : "Add a paper, slide deck, or other document to read it here."}
            </p>
          )}
          {pinnedRevision && (
            <ResearchReaderBoundary key={`pinned:${pinnedRevision}`}>
              <DocumentReader
                key={`pinned-${pinnedRevision}:${pinnedSelection?.start ?? ""}:${pinnedSelection?.page ?? ""}`}
                workspaceId={workspaceId}
                revisionId={pinnedRevision}
                initialSelection={pinnedSelection}
                annotations={[]}
                onSelection={onSelection}
                onError={reportError}
                readonly
              />
            </ResearchReaderBoundary>
          )}
        </Suspense>
      </div>
      {selectionAction && (
        <form
          className="mt-3 rounded-lg border border-gray-200 bg-white p-3 dark:border-neutral-800 dark:bg-neutral-950"
          onSubmit={(e) => {
            e.preventDefault();
            onSubmitSelection();
          }}
        >
          <label className="block text-ui-label">
            {ACTION_TITLES[selectionAction.action]}
            <textarea
              aria-label="Selection action text"
              className={`${input} mt-2`}
              rows={2}
              value={selectionBody}
              onChange={(e) => setSelectionBody(e.target.value)}
            />
          </label>
          <div className="mt-2 flex gap-2">
            <button className={button} disabled={!selectionBody.trim()}>
              {ACTION_BUTTONS[selectionAction.action]}
            </button>
            <button
              className={button}
              type="button"
              onClick={onCancelSelection}
            >
              Cancel
            </button>
          </div>
        </form>
      )}
      {data.anchors.length > 0 && (
        <details className={`mt-3 max-h-40 overflow-auto ${muted}`}>
          <summary className="cursor-pointer">
            Saved passages ({data.anchors.length})
          </summary>
          {data.anchors.map((a) => (
            <div key={a.id} className="mt-2 flex flex-wrap gap-3">
              <button
                className={`${linkButton} text-left`}
                onClick={() => openAnnotation(a)}
              >
                {a.body.body}
              </button>
              <button
                disabled={!revisionId}
                className={linkButton}
                onClick={() => checkMapping(a)}
              >
                Find in the open document
              </button>
            </div>
          ))}
          {mapping && <p className="mt-2">{mapping}</p>}
        </details>
      )}
    </div>
  );
}
