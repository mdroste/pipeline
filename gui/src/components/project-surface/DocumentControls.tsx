import DocumentBulkOutputLocks, {
  importedLockRows,
  type DocumentLockReview,
} from "./DocumentBulkOutputLocks";
import OutputFileLocks from "./OutputFileLocks";
import useAgentFileLocks from "../../hooks/useAgentFileLocks";
import {
  documentLockFiles,
  type OutputLockFiles,
} from "../../lib/outputLockFiles";
import { useProjectEnvironment } from "../../lib/projectEnvironment";
import { documentSourcePath } from "../../lib/project-overview/documentSource";
import { resolveFileLink } from "../../lib/fileLinks";
import { workspaceFileAdapter } from "../../lib/fileWorkspaceClient";
import { notify } from "../DialogService";
import Popover from "../../ui/Popover";
import WorkspaceMenu from "../WorkspaceMenu";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import { Menu, MenuItem } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import DocumentMenuItems, {
  type DocumentMenuActions,
} from "./DocumentMenuItems";
import DocumentList, { type DocumentFilters } from "./DocumentList";
import useDocumentFacts from "./useDocumentFacts";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import { flushDrafts } from "../../lib/flushDrafts";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { documentType, documentTypeLabel } from "../../lib/documentTypes";
import type {
  DocumentVersion,
  PaperWithRevision,
  ResearchPaper,
} from "../../lib/workbench/researchTypes";
import { researchClient } from "../../lib/workbench/researchClient";
import { projectClient } from "../../lib/projectClient";
import { plural } from "../../lib/format";
import { dateLabel } from "../../lib/time";
import DocumentCapturedFiles, {
  type CapturedSource,
} from "./DocumentCapturedFiles";
import DocumentDetails from "./DocumentDetails";
import { op, type SurfaceApi } from "./shared";

export default function DocumentControls({
  data,
  workspaceId,
  revisionId,
  onSelect: selectRevision,
  run,
  reportError,
  onImport,
  onAddVersion,
  root,
  paths = [],
  onOpenSource,
  onAskSource,
  saveSettings,
  toolsRef,
  onCompare,
  onAttach,
  onCompareCaptured,
  onDiscover,
  comparing,
  comparison,
  capturedFiles = [],
  onIdentity,
  listing = false,
  onToggleList,
  children,
}: Pick<SurfaceApi, "data" | "workspaceId" | "run" | "reportError"> & {
  toolsRef?: (node: HTMLDivElement | null) => void;
  onCompare?: () => void;
  onAttach?: () => void;
  onDiscover?: () => void;
  /** Show the list of documents in place of the reading toolbar. */
  listing?: boolean;
  /** Switches between the list and the open document (All documents). */
  onToggleList?: () => void;
  comparing?: boolean;
  /** The comparison's own menu items, drawn first each time the menu opens. */
  comparison?: () => ReactNode;
  /** The files saved with each open copy that was captured from a folder. */
  capturedFiles?: CapturedSource[];
  onIdentity?: (id: string, title: string) => void;
  onCompareCaptured?: (prior: string) => void;
  root?: string | null;
  paths?: string[];
  onOpenSource?: (path: string) => void;
  onAskSource?: (path: string) => void;
  saveSettings?: SurfaceApi["saveSettings"];
  revisionId: string | null;
  onSelect: (id: string | null) => void;
  onImport: () => void;
  onAddVersion?: () => void;
  children?: ReactNode;
}) {
  const onSelect = (id: string | null) => {
    try {
      flushDrafts();
      if (selected && versions.some((version) => version.id === id))
        setHistoricalOwner({ revisionId: id!, paperId: selected.paper.id });
      selectRevision(id);
      setBrowse(false);
    } catch (error) {
      reportError(error);
    }
  };
  const [browse, setBrowse] = useState(false);
  const [menu, setMenu] = useState(false);
  const [details, setDetails] = useState<"source" | "details" | null>(null);
  const [choosingFile, setChoosingFile] = useState(false);
  const { embeddedDialogs } = useProjectEnvironment();
  const [lockTarget, setLockTarget] = useState<{
    workspaceId: string;
    root: string;
    files: OutputLockFiles;
  } | null>(null);
  const [bulkReview, setBulkReview] = useState<DocumentLockReview | null>(null);
  const locks = useAgentFileLocks(
    lockTarget || bulkReview ? workspaceId : undefined,
  );
  const pickerRef = useRef<HTMLButtonElement>(null);
  const versionLabelId = useId();
  const moreRef = useRef<HTMLButtonElement>(null);
  const [filters, setFilters] = useState<DocumentFilters>({
    search: "",
    type: "",
    archived: false,
  });
  const [quick, setQuick] = useState("");
  const [historicalOwner, setHistoricalOwner] = useState<{
    revisionId: string;
    paperId: string;
  } | null>(null);
  const direct = data.papers.find(
    (document) => document.revision?.id === revisionId,
  );
  const selected =
    direct ??
    data.papers.find(
      (document) =>
        historicalOwner?.revisionId === revisionId &&
        document.paper.id === historicalOwner.paperId,
    );
  const [history, setHistory] = useState<{
    paperId: string;
    versions: DocumentVersion[];
  } | null>(null);
  useEffect(() => {
    let live = true;
    if (revisionId && !direct) {
      void projectClient
        .read(workspaceId, revisionId)
        .then((view) => {
          if (live)
            setHistoricalOwner({ revisionId, paperId: view.revision.paperId });
        })
        .catch((error) => {
          if (live) reportError(error);
        });
    }
    return () => {
      live = false;
    };
  }, [workspaceId, revisionId, direct?.paper.id, reportError]);
  useEffect(() => {
    let live = true;
    if (selected)
      void researchClient
        .documentVersions(workspaceId, selected.paper.id)
        .then((versions) => {
          if (live) setHistory({ paperId: selected.paper.id, versions });
        })
        .catch((error) => {
          if (live) reportError(error);
        });
    return () => {
      live = false;
    };
  }, [workspaceId, selected?.paper.id, selected?.paper.updatedAt, reportError]);
  const ordered = [...data.papers]
    .filter((document) => document.revision)
    .sort(
      (a, b) =>
        Number(Boolean(b.paper.pinned)) - Number(Boolean(a.paper.pinned)) ||
        b.paper.updatedAt?.localeCompare(a.paper.updatedAt) ||
        a.paper.title.localeCompare(b.paper.title),
    );
  const matches = (title: string, text: string) =>
    title.toLocaleLowerCase().includes(text.toLocaleLowerCase());
  const visible = ordered.filter(
    ({ paper }) =>
      Boolean(paper.archived) === filters.archived &&
      (!filters.type || documentType(paper) === filters.type) &&
      matches(paper.title, filters.search),
  );
  // The quick switcher above the reader lists current documents only; the
  // list on the page also finds archived ones.
  const switchable = ordered.filter(
    ({ paper }) =>
      (!paper.archived || paper.id === selected?.paper.id) &&
      matches(paper.title, quick),
  );
  const facts = useDocumentFacts(workspaceId, root, ordered, listing);
  const versions =
    history?.paperId === selected?.paper.id ? (history?.versions ?? []) : [];
  const update = (paper: ResearchPaper, patch: Partial<ResearchPaper>) =>
    run(() =>
      researchClient.updateDocument({
        workspaceId,
        paperId: paper.id,
        expectedRevision: paper.revision,
        ...patch,
        operationId: op(),
      }),
    );
  // The More menu acts on the open document; the picker's rows and its
  // trigger open the same items on right-click.
  const documentMenu = useContextMenu<PaperWithRevision>();
  const addVersion =
    revisionId && onAddVersion
      ? () => {
          setBrowse(false);
          onAddVersion();
        }
      : undefined;
  const capturedFile =
    !listing && capturedFiles.length > 0
      ? () => {
          setBrowse(false);
          setChoosingFile(true);
        }
      : undefined;
  const documentActions = (
    document: PaperWithRevision,
  ): DocumentMenuActions => {
    const { paper } = document;
    const open = paper.id === selected?.paper.id;
    const current =
      !paper.archived &&
      document.revision &&
      (!open || revisionId === document.revision.id);
    const overrides = data.settings.body.outputSources;
    const source =
      overrides?.[paper.id] ?? documentSourcePath(document, root, paths);
    const native =
      current && root && /^(docx|pptx)$/.test(document.revision!.inputKind)
        ? resolveFileLink(
            "",
            encodeURIComponent(document.revision!.entrypoint),
            root,
          )?.path
        : null;
    const lockFiles = embeddedDialogs
      ? null
      : documentLockFiles(document, root, source);
    return {
      attach: open && !listing ? onAttach : undefined,
      compare: open && !listing ? onCompare : undefined,
      chooseSource:
        open &&
        !listing &&
        current &&
        root &&
        saveSettings &&
        !(source && onOpenSource)
          ? () => {
              setBrowse(false);
              setDetails("source");
            }
          : undefined,
      fileLocks: lockFiles
        ? () => {
            setBrowse(false);
            setLockTarget({ workspaceId, root: root!, files: lockFiles });
          }
        : undefined,
      source:
        current && source && onOpenSource
          ? () => onOpenSource(source)
          : undefined,
      capturedFile: open ? capturedFile : undefined,
      askSource:
        current && source && onAskSource
          ? () => onAskSource(source)
          : undefined,
      external: native
        ? () =>
            void workspaceFileAdapter({ workspaceId }).external!(native).catch(
              reportError,
            )
        : undefined,
      captureOffice:
        native && open
          ? () =>
              void run(async () => {
                const before = document.revision!;
                const next = await researchClient.importPaper(
                  {
                    workspaceId,
                    paperId: paper.id,
                    title: paper.title,
                    role: paper.role,
                    documentType: documentType(paper),
                    path: before.entrypoint,
                    operationId: op(),
                  },
                  before.id,
                );
                if (next.revision && next.revision.id !== before.id) {
                  onCompareCaptured?.(before.id);
                  onSelect(next.revision.id);
                  notify("Captured the saved Office version.", "success");
                } else
                  notify("The saved file matches the current version.", "info");
              })
          : undefined,
      read:
        open && listing && revisionId
          ? () => onSelect(revisionId)
          : !open && document.revision
            ? () => onSelect(document.revision!.id)
            : undefined,
      title: paper.title,
      addVersion: open ? addVersion : undefined,
      makeCurrent:
        open && revisionId && paper.currentRevisionId !== revisionId
          ? () => void update(paper, { currentRevisionId: revisionId })
          : undefined,
      details:
        open && !listing
          ? () => {
              setBrowse(false);
              setDetails("details");
            }
          : undefined,
      archive: {
        archived: Boolean(paper.archived),
        toggle: () => void update(paper, { archived: !paper.archived }),
      },
    };
  };
  const moreActions = selected
    ? documentActions(selected)
    : { addVersion, capturedFile };
  // Rendered inside the picker while it is open, so a press in the menu
  // counts as inside the picker and leaves it open.
  const documentContextMenu = (
    <ContextMenu
      menu={documentMenu}
      label={`Actions for ${documentMenu.target?.paper.title ?? "document"}`}
    >
      {documentMenu.target && (
        <DocumentMenuItems actions={documentActions(documentMenu.target)} />
      )}
    </ContextMenu>
  );
  // document_versions is ordered by captured time descending, including when
  // an earlier version has explicitly been made current.
  const versionName = (id: string | null) => {
    const index = versions.findIndex((version) => version.id === id);
    const currentIndex = versions.findIndex(
      (version) => version.id === selected?.paper.currentRevisionId,
    );
    const status =
      selected?.paper.currentRevisionId === id
        ? "Current"
        : index >= 0 && currentIndex > index
          ? "Newer"
          : "Earlier";
    return index < 0
      ? status === "Current"
        ? status
        : "Earlier version"
      : `Version ${versions.length - index} · ${status}`;
  };
  const versionLabel = versionName(revisionId);
  const title = selected?.paper.title;
  const shortVersion = versionLabel
    .replace(/^Version (\d+)/, "v$1")
    .replace(" · Current", "");
  const identity =
    title &&
    [title, versionLabel, selected?.paper.archived && "Archived"]
      .filter(Boolean)
      .join(" · ");
  useEffect(() => {
    if (revisionId && title)
      onIdentity?.(revisionId, title + " · " + versionLabel);
  }, [onIdentity, revisionId, title, versionLabel]);
  const lockMultiple = () => {
    if (!root) return;
    const rows = importedLockRows(
      ordered,
      root,
      paths,
      data.settings.body.outputSources,
    );
    setBulkReview({
      workspaceId,
      root,
      rows,
      unavailable: ordered.length - rows.length,
      query: filters.search,
      type: filters.type,
      archived: filters.archived,
    });
  };
  const toggle = onToggleList && (
    <IconButton
      size={listing || toolsRef ? "xs" : "md"}
      label={listing ? "Return to document" : "All documents"}
      tooltipSide="bottom"
      onClick={onToggleList}
    >
      <Icon name={listing ? "arrow-left" : "book"} />
    </IconButton>
  );
  const dialogs = (
    <>
      {bulkReview?.workspaceId === workspaceId && bulkReview.root === root && (
        <DocumentBulkOutputLocks
          review={bulkReview}
          locks={locks}
          onClose={() => setBulkReview(null)}
          onLocked={(count) => {
            setBulkReview(null);
            notify(
              plural(count, "document") + " locked for assistants.",
              "success",
            );
          }}
        />
      )}
      {lockTarget?.workspaceId === workspaceId && (
        <OutputFileLocks
          workspaceId={workspaceId}
          root={lockTarget.root}
          target={lockTarget.files}
          locks={locks}
          onClose={() => setLockTarget(null)}
        />
      )}
    </>
  );
  if (listing)
    return (
      <>
        {dialogs}
        <DocumentList
          documents={visible}
          total={ordered.length}
          openPaperId={selected?.paper.id}
          facts={facts}
          filters={filters}
          onFilters={setFilters}
          onOpen={(document) =>
            onSelect(
              document.paper.id === selected?.paper.id && revisionId
                ? revisionId
                : document.revision!.id,
            )
          }
          menu={documentMenu}
          onAdd={onImport}
          lead={toggle}
          actions={
            <>
              {(onDiscover ||
                (root && !embeddedDialogs && ordered.length > 0)) && (
                <WorkspaceMenu size="xs" label="More actions">
                  {onDiscover && (
                    <MenuItem onSelect={onDiscover}>Discover outputs…</MenuItem>
                  )}
                  {root && !embeddedDialogs && ordered.length > 0 && (
                    <MenuItem onSelect={lockMultiple}>
                      Lock several documents…
                    </MenuItem>
                  )}
                </WorkspaceMenu>
              )}
              {ordered.length > 0 && (
                <Button size="xs" variant="primary" onClick={onImport}>
                  Add document
                </Button>
              )}
            </>
          }
        />
        {documentContextMenu}
      </>
    );
  return (
    <div className="document-toolbar" data-reading={!!toolsRef || undefined}>
      {dialogs}
      {toggle}
      <Button
        ref={pickerRef}
        variant="quiet"
        size={toolsRef ? "xs" : "sm"}
        align="start"
        className="document-picker-trigger"
        tooltip={identity}
        tooltipSide="bottom"
        aria-label={
          comparing ? "Choose another version" : "Choose document and version"
        }
        aria-description={identity}
        aria-haspopup="dialog"
        aria-expanded={browse}
        onClick={() => setBrowse(!browse)}
        onContextMenu={
          selected ? documentMenu.onContextMenu(selected) : undefined
        }
      >
        <span className="truncate text-ink">
          {title ?? "Choose a document"}
        </span>
        {revisionId && (
          <span className="shrink-0 text-ui-meta font-normal text-ink-muted">
            {toolsRef ? shortVersion : versionLabel}
            {selected?.paper.archived && " · Archived"}
          </span>
        )}
        <Icon size="sm" name="chevron-down" className="shrink-0" />
      </Button>
      <div className="document-toolbar-actions">
        {toolsRef && <div ref={toolsRef} className="contents" />}
        {children}
        <IconButton
          ref={moreRef}
          size={toolsRef ? "xs" : "md"}
          label="More actions"
          tooltipSide="bottom"
          aria-haspopup="menu"
          aria-expanded={menu}
          disabled={!selected && !addVersion && !comparison && !capturedFile}
          onClick={() => setMenu(!menu)}
        >
          <Icon name="more" />
        </IconButton>
      </div>
      <Menu
        open={menu}
        onClose={() => setMenu(false)}
        anchorRef={moreRef}
        label="More actions"
      >
        {menu && comparison?.()}
        <DocumentMenuItems actions={moreActions} />
      </Menu>
      <DocumentCapturedFiles
        open={choosingFile}
        onClose={() => setChoosingFile(false)}
        anchorRef={moreRef}
        sources={capturedFiles}
        named={Boolean(comparing)}
      />
      {!browse && documentContextMenu}
      <Popover
        open={browse}
        onClose={() => setBrowse(false)}
        anchorRef={pickerRef}
        label="Choose document and version"
        width={440}
      >
        <section aria-label="Document browser" className="space-y-3 p-3">
          <TextField
            type="search"
            label="Search documents"
            hideLabel
            placeholder="Find a document…"
            value={quick}
            onChange={(e) => setQuick(e.target.value)}
          />
          <div className="max-h-60 overflow-y-auto">
            {switchable.map((document) => (
              <Button
                key={document.paper.id}
                variant="quiet"
                align="start"
                block
                aria-current={
                  selected?.paper.id === document.paper.id ? "true" : undefined
                }
                className={`justify-between gap-3 text-ink ${selected?.paper.id === document.paper.id ? "bg-raised font-medium" : "font-normal"}`}
                onClick={() => onSelect(document.revision!.id)}
                onContextMenu={documentMenu.onContextMenu(document)}
              >
                <span className="truncate">{document.paper.title}</span>
                <span className="shrink-0 text-ui-meta text-ink-muted">
                  {documentTypeLabel(document.paper)}
                  {document.paper.pinned ? " · Pinned" : ""}
                </span>
              </Button>
            ))}
            {!switchable.length && <EmptyState compact title="No matches." />}
          </div>
          {selected && (
            <div className="space-y-1">
              <span id={versionLabelId} className="ui-field-label">
                Version of {selected.paper.title}
              </span>
              <Select
                labelledBy={versionLabelId}
                className="w-full"
                value={revisionId ?? ""}
                onChange={(id) => onSelect(id)}
                options={[
                  ...(!versions.some((v) => v.id === revisionId) && revisionId
                    ? [{ value: revisionId, label: versionLabel }]
                    : []),
                  ...versions.map((v) => ({
                    value: v.id,
                    label: `${versionName(v.id)} · ${dateLabel(v.capturedAt)}`,
                  })),
                ]}
              />
            </div>
          )}
          {documentContextMenu}
        </section>
      </Popover>
      <Popover
        open={!!details && Boolean(selected)}
        onClose={() => setDetails(null)}
        anchorRef={moreRef}
        label="Document details"
        width={440}
      >
        {selected && (
          <div className="p-4">
            <h2 className="mb-3 text-ui-title font-semibold">
              Document details
            </h2>
            <DocumentDetails
              focusSource={details === "source"}
              key={`${selected.paper.id}:${selected.paper.revision}`}
              document={selected}
              update={update}
              source={
                data.settings.body.outputSources?.[selected.paper.id] ?? ""
              }
              inferred={documentSourcePath(selected, root, paths)}
              paths={paths}
              onSource={
                saveSettings && root
                  ? async (path) => {
                      const outputSources = {
                        ...data.settings.body.outputSources,
                      };
                      if (path) outputSources[selected.paper.id] = path;
                      else delete outputSources[selected.paper.id];
                      await saveSettings({ outputSources });
                    }
                  : undefined
              }
            />
          </div>
        )}
      </Popover>
    </div>
  );
}
