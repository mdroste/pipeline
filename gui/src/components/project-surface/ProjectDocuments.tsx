import "./ProjectDocuments.css";
import { addContextObject } from "../WorkspaceContextTray";
import ResearchReaderBoundary from "../ResearchReaderBoundary";
import { lazy, Suspense, useCallback, useState, useRef } from "react";
import {
  projectClient,
  type Annotation,
  type DocumentSelection,
  type ProjectRecord,
} from "../../lib/projectClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { button, input, linkButton, muted, type SurfaceApi } from "./shared";
const DocumentReader = lazy(() => import("../WorkspaceDocumentReader"));

import DiscoverOutputs from "./DiscoverOutputs";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import DocumentControls from "./DocumentControls";
import type { SelectionActionKind } from "./types";

interface Props extends SurfaceApi {
  paths?: string[];
  onOpenSource?: (path: string) => void;
  onAskSource?: (path: string) => void;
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
  onDiscoveryClose?: () => Promise<void>;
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
  const [discover, setDiscover] = useState(false);
  const { embeddedDialogs } = useProjectEnvironment();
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
  const [swapped, swap] = useState(false);
  const [sync, setSync] = useState(false);
  const [showPinned, setShowPinned] = useState(false);
  const [identities, setIdentities] = useState<Record<string, string>>({});
  const identify = useCallback(
    (id: string, name: string) =>
      setIdentities((old) => (old[id] === name ? old : { ...old, [id]: name })),
    [],
  );
  const canDiscover = props.workspace?.root && !embeddedDialogs;
  const pair = Boolean(
    pinnedRevision && revisionId && pinnedRevision !== revisionId,
  );
  const scrolling = useRef(new WeakMap<HTMLElement, number>());
  const checkMapping = (annotation: ProjectRecord<Annotation>) => {
    if (!revisionId) return;
    void projectClient
      .map(workspaceId, annotation.id, revisionId)
      .then((result) => setMapping(`${result.status}: ${result.explanation}`))
      .catch((e) => reportError(workbenchErrorMessage(e)));
  };
  return (
    <div className="project-document-reader flex min-h-0 flex-1 flex-col p-4">
      {discover && (
        <DiscoverOutputs
          workspaceId={workspaceId}
          onDone={async () => {
            await props.onDiscoveryClose?.().catch(reportError);
            setDiscover(false);
          }}
        />
      )}
      <DocumentControls
        onCompareCaptured={setPinnedRevision}
        onIdentity={identify}
        comparing={!!pinnedRevision}
        onDiscover={canDiscover ? () => setDiscover(true) : undefined}
        root={props.workspace?.root}
        paths={props.paths}
        saveSettings={saveSettings}
        onOpenSource={props.onOpenSource}
        onAskSource={props.onAskSource}
        data={data}
        workspaceId={workspaceId}
        revisionId={revisionId}
        run={props.run}
        reportError={reportError}
        onImport={onImport}
        onAddVersion={onAddVersion}
        onSelect={(id) => {
          setShowPinned(false);
          setMapping("");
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
          onClick={() => {
            swap(false);
            setSync(false);
            setShowPinned(false);
            setPinnedRevision(pinnedRevision ? null : revisionId);
          }}
        >
          {pinnedRevision ? "Close comparison" : "Compare"}
        </button>
        {pair && (
          <>
            <button
              className={button}
              type="button"
              onClick={() => swap((v) => !v)}
            >
              Swap
            </button>
            <label className="compare-sync">
              <input
                type="checkbox"
                checked={sync}
                onChange={(event) => setSync(event.currentTarget.checked)}
              />{" "}
              Sync scrolling
            </label>
          </>
        )}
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
      {pinnedRevision && !pair && (
        <p className="mb-2 text-ui-label text-ink-muted" role="status">
          Choose another version or document above to compare with the pinned
          copy.
        </p>
      )}
      {pair && (
        <div
          className="compare-switch"
          role="group"
          aria-label="Visible version"
        >
          {[revisionId, pinnedRevision].map((id) => (
            <button
              type="button"
              key={id}
              aria-pressed={(id === pinnedRevision) === showPinned}
              onClick={() => setShowPinned(id === pinnedRevision)}
            >
              {id === pinnedRevision ? "Pinned" : "Reading"} ·{" "}
              {identities[id!] ?? "Saved copy"}
            </button>
          ))}
        </div>
      )}
      <div
        className="project-document-panes"
        data-layout={pair ? layout : "single"}
        onScrollCapture={(event) => {
          if (!sync || !pair) return;
          const el = event.target as HTMLElement;
          if (
            !el.matches(
              "[data-document-scroll]:not(.hidden),.pdf-scroll-container",
            )
          )
            return;
          const expected = scrolling.current.get(el);
          scrolling.current.delete(el);
          if (expected !== undefined && Math.abs(expected - el.scrollTop) < 1)
            return;
          const range = el.scrollHeight - el.clientHeight;
          if (range <= 0) return;
          const peer = event.currentTarget.querySelector<HTMLElement>(
            `[data-reader]:not([data-reader="${el.closest<HTMLElement>("[data-reader]")?.dataset.reader}"]) :is([data-document-scroll]:not(.hidden),.pdf-scroll-container)`,
          );
          if (!peer || !peer.clientHeight) return;
          peer.scrollTop =
            (el.scrollTop / range) * (peer.scrollHeight - peer.clientHeight);
          scrolling.current.set(peer, peer.scrollTop);
        }}
      >
        {!revisionId && !pinnedRevision && (
          <div className={`p-8 text-sm ${muted}`}>
            <p>
              {versions.length
                ? "Choose a document above."
                : "Add a paper, slide deck, or other document to read it here."}
            </p>
            <button type="button" className={button} onClick={onImport}>
              Add document
            </button>
            {canDiscover && (
              <button
                type="button"
                className={button}
                onClick={() => setDiscover(true)}
              >
                Discover outputs
              </button>
            )}
          </div>
        )}
        {[
          ...new Set(
            swapped
              ? [pinnedRevision, revisionId]
              : [revisionId, pinnedRevision],
          ),
        ].map((id) => {
          if (!id) return null;
          const pinned = id === pinnedRevision;
          const selection = pinned ? pinnedSelection : initialSelection;
          return (
            <section
              key={id}
              data-reader={pinned ? "pinned" : "reading"}
              data-inactive={(pair && pinned !== showPinned) || undefined}
              className="flex flex-col min-h-0 min-w-0"
            >
              {pinnedRevision && (
                <h3 className="reader-identity">
                  {pinned ? "Pinned" : "Reading"} ·{" "}
                  {identities[id] ??
                    versions.find((doc) => doc.revision?.id === id)?.paper
                      .title ??
                    "Saved copy"}
                </h3>
              )}
              <Suspense fallback={<p role="status">Loading reader…</p>}>
                <ResearchReaderBoundary>
                  <DocumentReader
                    key={`${id}:${selection?.start ?? ""}:${selection?.page ?? ""}`}
                    workspaceId={workspaceId}
                    revisionId={id}
                    initialSelection={selection}
                    annotations={pinned ? [] : annotations}
                    onSelection={onSelection}
                    onError={reportError}
                    readonly={pinned}
                  />
                </ResearchReaderBoundary>
              </Suspense>
            </section>
          );
        })}
      </div>
      {selectionAction && (
        <form
          className="mt-3 border-t border-line py-3"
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
