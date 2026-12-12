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
import { Menu } from "../../ui/Menu";
import { ContextMenu, useContextMenu } from "../../ui/ContextMenu";
import DocumentMenuItems, {
  type DocumentMenuActions,
} from "./DocumentMenuItems";
import { flushDrafts } from "../../lib/flushDrafts";
import { useEffect, useRef, useState, type ReactNode } from "react";
import {
  documentType,
  documentTypeLabel,
  documentTypes,
  type DocumentType,
} from "../../lib/documentTypes";
import type {
  DocumentVersion,
  PaperWithRevision,
  ResearchPaper,
} from "../../lib/workbench/researchTypes";
import { researchClient } from "../../lib/workbench/researchClient";
import { projectClient } from "../../lib/projectClient";
import { button, input, formatDate, op, type SurfaceApi } from "./shared";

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
  onCompareCaptured,
  onDiscover,
  comparing,
  onIdentity,
  children,
}: Pick<SurfaceApi, "data" | "workspaceId" | "run" | "reportError"> & {
  onDiscover?: () => void;
  comparing?: boolean;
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
  const sourceRef = useRef<HTMLButtonElement>(null);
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
  const moreRef = useRef<HTMLButtonElement>(null);
  const [search, setSearch] = useState("");
  const [filter, setFilter] = useState("");
  const [archive, setArchive] = useState(false);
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
  const visible = ordered.filter(
    ({ paper }) =>
      Boolean(paper.archived) === archive &&
      (!filter || documentType(paper) === filter) &&
      paper.title.toLocaleLowerCase().includes(search.toLocaleLowerCase()),
  );
  const versions =
    history?.paperId === selected?.paper.id ? (history?.versions ?? []) : [];
  const update = (paper: ResearchPaper, patch: Partial<ResearchPaper>) =>
    run(() =>
      researchClient.updateDocument({
        workspaceId,
        paperId: paper.id,
        expectedUpdatedAt: paper.updatedAt,
        title: paper.title,
        documentType: documentType(paper),
        pinned: Boolean(paper.pinned),
        archived: Boolean(paper.archived),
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
                  notify("Saved Office version captured", "success");
                } else
                  notify("The saved file matches the current version", "info");
              })
          : undefined,
      read:
        !open && document.revision
          ? () => onSelect(document.revision!.id)
          : undefined,
      title: paper.title,
      addVersion: open ? addVersion : undefined,
      makeCurrent:
        open && revisionId && paper.currentRevisionId !== revisionId
          ? () => void update(paper, { currentRevisionId: revisionId })
          : undefined,
      details: open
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
  const moreActions = selected ? documentActions(selected) : { addVersion };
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
  useEffect(() => {
    if (revisionId && title)
      onIdentity?.(revisionId, title + " · " + versionLabel);
  }, [onIdentity, revisionId, title, versionLabel]);
  return (
    <div className="document-toolbar">
      {bulkReview?.workspaceId === workspaceId && bulkReview.root === root && (
        <DocumentBulkOutputLocks
          review={bulkReview}
          locks={locks}
          onClose={() => setBulkReview(null)}
          onLocked={(count) => {
            setBulkReview(null);
            notify(
              count === 1
                ? "Locked files for 1 output"
                : "Locked files for " + count + " outputs",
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
      <button
        ref={pickerRef}
        className="ui-button document-picker-trigger"
        aria-label={
          comparing ? "Choose another version" : "Choose document and version"
        }
        aria-description={title ? title + " · " + versionLabel : undefined}
        aria-haspopup="dialog"
        aria-expanded={browse}
        onClick={() => setBrowse(!browse)}
        onContextMenu={
          selected ? documentMenu.onContextMenu(selected) : undefined
        }
      >
        <span className="truncate">
          {selected?.paper.title ?? "Choose a document"}
        </span>
        {revisionId && (
          <span className="shrink-0 text-ui-meta text-ink-muted">
            {versionLabel}
          </span>
        )}
      </button>
      <div className="document-toolbar-actions">
        {selected?.paper.archived ? (
          <button className={button} onClick={moreActions.archive?.toggle}>
            Restore document
          </button>
        ) : moreActions.source ? (
          <button className={button} onClick={moreActions.source}>
            Edit source
          </button>
        ) : selected &&
          root &&
          saveSettings &&
          selected.revision?.id === revisionId ? (
          <button
            ref={sourceRef}
            className={button}
            onClick={() => setDetails("source")}
          >
            Choose source
          </button>
        ) : null}
        {children}
        <button
          ref={moreRef}
          className="ui-button ui-button--quiet"
          aria-haspopup="menu"
          aria-expanded={menu}
          disabled={!selected && !addVersion}
          onClick={() => setMenu(!menu)}
        >
          More
        </button>
      </div>
      <Menu
        open={menu}
        onClose={() => setMenu(false)}
        anchorRef={moreRef}
        label="Document actions"
      >
        <DocumentMenuItems actions={moreActions} />
      </Menu>
      {!browse && documentContextMenu}
      <Popover
        open={browse}
        onClose={() => setBrowse(false)}
        anchorRef={pickerRef}
        label="Choose document and version"
        width={440}
      >
        <section aria-label="Document browser" className="space-y-3 p-3">
          <input
            aria-label="Search documents"
            type="search"
            className={input}
            placeholder="Find a document…"
            value={search}
            onChange={(e) => setSearch(e.target.value)}
          />
          <div className="flex gap-2">
            <select
              aria-label="Filter document type"
              className={input}
              value={filter}
              onChange={(e) => setFilter(e.target.value)}
            >
              <option value="">All types</option>
              {documentTypes.map((type) => (
                <option key={type.id} value={type.id}>
                  {type.label}
                </option>
              ))}
            </select>
            <label className="flex items-center gap-2 text-ui-label">
              <input
                type="checkbox"
                checked={archive}
                onChange={(e) => setArchive(e.target.checked)}
              />
              Archived
            </label>
          </div>
          <div className="max-h-60 overflow-y-auto">
            {visible.map((document) => (
              <button
                key={document.paper.id}
                className={`flex w-full items-center justify-between gap-3 rounded px-3 py-2 text-left text-ui-label hover:bg-raised ${selected?.paper.id === document.paper.id ? "bg-raised font-medium" : ""}`}
                onClick={() => onSelect(document.revision!.id)}
                onContextMenu={documentMenu.onContextMenu(document)}
              >
                <span className="truncate">{document.paper.title}</span>
                <span className="shrink-0 text-ui-meta text-ink-muted">
                  {documentTypeLabel(document.paper)}
                  {document.paper.pinned ? " · Pinned" : ""}
                </span>
              </button>
            ))}
            {!visible.length && (
              <p className="p-3 text-ui-label text-ink-muted">
                No matching documents.
              </p>
            )}
          </div>
          {selected && (
            <label className="block space-y-1 text-ui-label">
              Version of {selected.paper.title}
              <select
                aria-label="Document version"
                className={input}
                value={revisionId ?? ""}
                onChange={(e) => onSelect(e.target.value)}
              >
                {!versions.some((v) => v.id === revisionId) && revisionId && (
                  <option value={revisionId}>{versionLabel}</option>
                )}
                {versions.map((v) => (
                  <option key={v.id} value={v.id}>
                    {versionName(v.id)} · {formatDate(v.capturedAt)}
                  </option>
                ))}
              </select>
            </label>
          )}
          <footer className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-3">
            <button
              className={button}
              onClick={() => {
                setBrowse(false);
                onImport();
              }}
            >
              Add document
            </button>
            {onDiscover && (
              <button
                type="button"
                className={button}
                onClick={() => {
                  setBrowse(false);
                  onDiscover();
                }}
              >
                Discover outputs
              </button>
            )}
            {root && !embeddedDialogs && ordered.length > 0 && (
              <button
                type="button"
                className={button}
                onClick={() => {
                  const rows = importedLockRows(
                    ordered,
                    root,
                    paths,
                    data.settings.body.outputSources,
                  );
                  pickerRef.current?.focus();
                  setBrowse(false);
                  setBulkReview({
                    workspaceId,
                    root,
                    rows,
                    unavailable: ordered.length - rows.length,
                    query: search,
                    type: filter,
                    archived: archive,
                  });
                }}
              >
                Lock multiple outputs…
              </button>
            )}
          </footer>
          {documentContextMenu}
        </section>
      </Popover>
      <Popover
        open={!!details && Boolean(selected)}
        onClose={() => setDetails(null)}
        anchorRef={details === "source" ? sourceRef : moreRef}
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
              key={`${selected.paper.id}:${selected.paper.updatedAt}`}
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

function DocumentDetails({
  focusSource,
  document,
  update,
  source,
  inferred,
  paths,
  onSource,
}: {
  focusSource: boolean;
  source: string;
  inferred: string | null;
  paths: string[];
  onSource?: (path: string) => Promise<void>;
  document: PaperWithRevision;
  update: (
    paper: ResearchPaper,
    patch: Partial<ResearchPaper>,
  ) => Promise<void>;
}) {
  const { paper } = document;
  const [draftSource, setDraftSource] = useState(source);
  const [title, setTitle] = useState(paper.title);
  const [type, setType] = useState<DocumentType>(documentType(paper));
  const [pinned, setPinned] = useState(Boolean(paper.pinned));
  return (
    <div className="text-ui-label text-ink-muted">
      <form
        className="mt-2 flex flex-wrap items-end gap-3"
        onSubmit={(e) => {
          e.preventDefault();
          void update(paper, {
            title: title.trim(),
            documentType: type,
            pinned,
          });
        }}
      >
        <label className="space-y-1">
          Name
          <input
            aria-label="Document name"
            className={input}
            maxLength={500}
            value={title}
            onChange={(e) => setTitle(e.target.value)}
          />
        </label>
        <label className="space-y-1">
          Document type
          <select
            aria-label="Document type"
            className={input}
            value={type}
            onChange={(e) => setType(e.target.value as DocumentType)}
          >
            {documentTypes.map((item) => (
              <option key={item.id} value={item.id}>
                {item.label}
              </option>
            ))}
          </select>
        </label>
        <label className="flex min-h-8 items-center gap-2">
          <input
            type="checkbox"
            checked={pinned}
            onChange={(e) => setPinned(e.target.checked)}
          />
          Pin
        </label>
        <button
          className={button}
          disabled={
            !title.trim() ||
            (title.trim() === paper.title &&
              type === documentType(paper) &&
              pinned === Boolean(paper.pinned))
          }
        >
          Save details
        </button>
      </form>
      {onSource && (
        <form
          className="mt-4 space-y-2 border-t border-line pt-3"
          onSubmit={(e) => {
            e.preventDefault();
            void onSource(draftSource.trim());
          }}
        >
          <label className="block">
            Working source
            <input
              className={input}
              data-autofocus={focusSource || undefined}
              list="output-source-paths"
              placeholder={inferred ?? "Project-relative source path"}
              value={draftSource}
              onChange={(e) => setDraftSource(e.target.value)}
            />
          </label>
          <datalist id="output-source-paths">
            {paths
              .filter((path) =>
                /\.(tex|qmd|rmd|typ|md|py|r|jl|do|txt)$/i.test(path),
              )
              .map((path) => (
                <option key={path} value={path} />
              ))}
          </datalist>
          <button className={button} disabled={draftSource.trim() === source}>
            Save source
          </button>
        </form>
      )}
    </div>
  );
}
