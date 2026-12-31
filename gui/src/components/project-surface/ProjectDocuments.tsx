import "./ProjectDocuments.css";
import { addContextObject } from "../WorkspaceContextTray";
import ResearchReaderBoundary from "../ResearchReaderBoundary";
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useState,
  useRef,
} from "react";
import {
  projectClient,
  type Annotation,
  type AnchorMapping,
  type DocumentSelection,
  type ProjectRecord,
} from "../../lib/projectClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Fold from "../../ui/Fold";
import { MenuItem, MenuLabel, MenuSeparator } from "../../ui/Menu";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import type { CapturedFiles } from "../WorkspaceDocumentReader";
import type { SurfaceApi } from "./shared";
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
const MAPPING: Record<AnchorMapping["status"], string> = {
  exact: "Found in the open document.",
  candidate: "Possible match in the open document.",
  ambiguous: "Several possible matches in the open document.",
  missing: "Not found in the open document.",
};
const LAYOUTS = [
  { value: "auto", label: "Auto" },
  { value: "side-by-side", label: "Side by side" },
  { value: "stacked", label: "Stacked" },
] as const;
const ACTION_BUTTONS: Record<SelectionActionKind, string> = {
  ask: "Ask",
  note: "Add note",
  task: "Add action item",
  revision: "Suggest a revision",
};

export default function ProjectDocuments(props: Props) {
  const [readerTools, setReaderTools] = useState<HTMLDivElement | null>(null);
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
  // All documents shows the list over an open document; opening any
  // document, here or from elsewhere in the project, returns to reading.
  const [listing, setListing] = useState(false);
  useEffect(() => setListing(false), [revisionId]);
  const showList = listing || (!revisionId && !pinnedRevision);
  const versions = data.papers.filter((p) => p.revision);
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
  const [captured, setCaptured] = useState<
    Partial<Record<"reading" | "pinned", CapturedFiles | null>>
  >({});
  const reportCaptured = useMemo(
    () => ({
      reading: (files: CapturedFiles | null) =>
        setCaptured((old) => ({ ...old, reading: files })),
      pinned: (files: CapturedFiles | null) =>
        setCaptured((old) => ({ ...old, pinned: files })),
    }),
    [],
  );
  const canDiscover = props.workspace?.root && !embeddedDialogs;
  const pair = Boolean(
    pinnedRevision && revisionId && pinnedRevision !== revisionId,
  );
  const toggleCompare = () => {
    swap(false);
    setSync(false);
    setShowPinned(false);
    setPinnedRevision(pinnedRevision ? null : revisionId);
  };
  const versionSwitch = useRef<HTMLDivElement>(null);
  // A narrow pane shows one version at a time under the switch, so it has
  // nothing to swap, sync or lay out. The stylesheet decides when that is.
  const comparisonItems = () =>
    versionSwitch.current?.getClientRects().length ? null : (
      <>
        <MenuLabel>Comparison</MenuLabel>
        {pair && (
          <>
            <MenuItem onSelect={() => swap((value) => !value)}>
              Swap sides
            </MenuItem>
            <MenuItem
              checked={sync}
              onSelect={() => setSync((value) => !value)}
            >
              Sync scrolling
            </MenuItem>
          </>
        )}
        <MenuLabel>Layout</MenuLabel>
        <div role="group" aria-label="Layout">
          {LAYOUTS.map(({ value, label }) => (
            <MenuItem
              key={value}
              checked={layout === value}
              onSelect={() => void saveSettings({ layout: value })}
            >
              {label}
            </MenuItem>
          ))}
        </div>
        <MenuSeparator />
      </>
    );
  const attachDocument = () => {
    if (!revisionId) return;
    void projectClient
      .read(workspaceId, revisionId)
      .then(({ revision }) =>
        addContextObject(workspaceId, {
          kind: "paper",
          id: revision.id,
          revision: revision.contentHash,
        }),
      )
      .catch((e) => reportError(workbenchErrorMessage(e)));
  };
  const scrolling = useRef(new WeakMap<HTMLElement, number>());
  const checkMapping = (annotation: ProjectRecord<Annotation>) => {
    if (!revisionId) return;
    void projectClient
      .map(workspaceId, annotation.id, revisionId)
      .then((result) =>
        setMapping(
          [MAPPING[result.status] ?? "", result.explanation]
            .filter(Boolean)
            .join(" "),
        ),
      )
      .catch((e) => reportError(workbenchErrorMessage(e)));
  };
  return (
    <div className="project-document-reader flex min-h-0 flex-1 flex-col px-3 pb-2">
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
        toolsRef={pinnedRevision ? undefined : setReaderTools}
        onCompare={revisionId && !pinnedRevision ? toggleCompare : undefined}
        onAttach={revisionId ? attachDocument : undefined}
        onCompareCaptured={setPinnedRevision}
        onIdentity={identify}
        comparing={!!pinnedRevision}
        comparison={pinnedRevision ? comparisonItems : undefined}
        capturedFiles={(["reading", "pinned"] as const).flatMap((side) => {
          const files = captured[side];
          return files
            ? [{ ...files, label: side === "pinned" ? "Pinned" : "Reading" }]
            : [];
        })}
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
        listing={showList}
        onToggleList={
          revisionId || pinnedRevision
            ? () => setListing((value) => !value)
            : undefined
        }
        onSelect={(id) => {
          setListing(false);
          setShowPinned(false);
          setMapping("");
          setRevisionId(id);
          setInitialSelection(undefined);
        }}
      >
        {pinnedRevision && (
          <Button onClick={toggleCompare}>Close comparison</Button>
        )}
      </DocumentControls>
      {!showList && pinnedRevision && !pair && (
        <p className="mb-2 text-ui-label text-ink-muted" role="status">
          Choose another version or document above to compare with the pinned
          copy.
        </p>
      )}
      {!showList && pair && (
        <div
          ref={versionSwitch}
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
        className={`project-document-panes ${showList ? "hidden" : ""}`}
        hidden={showList}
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
              <Suspense fallback={<Spinner label="Opening document…" />}>
                <ResearchReaderBoundary>
                  <DocumentReader
                    key={`${id}:${selection?.start ?? ""}:${selection?.page ?? ""}`}
                    workspaceId={workspaceId}
                    revisionId={id}
                    tools={pinnedRevision ? null : readerTools}
                    onCapturedFiles={
                      reportCaptured[pinned ? "pinned" : "reading"]
                    }
                    initialSelection={selection}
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
      {!showList && selectionAction && (
        <form
          className="mt-3 border-t border-line py-3"
          onSubmit={(e) => {
            e.preventDefault();
            onSubmitSelection();
          }}
        >
          <TextField
            multiline
            label={ACTION_TITLES[selectionAction.action]}
            rows={2}
            value={selectionBody}
            onChange={(e) => setSelectionBody(e.target.value)}
          />
          <div className="mt-2 flex gap-2">
            <Button type="submit" disabled={!selectionBody.trim()}>
              {ACTION_BUTTONS[selectionAction.action]}
            </Button>
            <Button onClick={onCancelSelection}>Cancel</Button>
          </div>
        </form>
      )}
      {!showList && data.anchors.length > 0 && (
        <Fold
          title={`Saved passages (${data.anchors.length})`}
          className="mt-3 max-h-40 overflow-auto"
        >
          {data.anchors.map((a) => (
            <div key={a.id} className="flex flex-wrap gap-3">
              <Button
                variant="link"
                className="text-left"
                onClick={() => openAnnotation(a)}
              >
                {a.body.body}
              </Button>
              <Button
                variant="link"
                disabled={!revisionId}
                onClick={() => checkMapping(a)}
              >
                Find in the open document
              </Button>
            </div>
          ))}
          {mapping && <p className="ui-muted">{mapping}</p>}
        </Fold>
      )}
    </div>
  );
}
