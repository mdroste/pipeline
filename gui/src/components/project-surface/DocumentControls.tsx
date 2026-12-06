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
  children,
}: Pick<SurfaceApi, "data" | "workspaceId" | "run" | "reportError"> & {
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
  const [details, setDetails] = useState(false);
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
    return {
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
            setDetails(true);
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
  const selectedVersion = versions.find((version) => version.id === revisionId);
  const versionLabel =
    selected?.paper.currentRevisionId === revisionId
      ? "Current"
      : selectedVersion
        ? formatDate(selectedVersion.capturedAt)
        : "Earlier version";
  return (
    <div className="document-toolbar">
      <button
        ref={pickerRef}
        className="ui-button document-picker-trigger"
        aria-label="Choose document and version"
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
                    {formatDate(v.capturedAt)}
                    {v.id === selected.paper.currentRevisionId
                      ? " · Current"
                      : ""}
                  </option>
                ))}
              </select>
            </label>
          )}
          <footer className="border-t border-line pt-3">
            <button
              className={button}
              onClick={() => {
                setBrowse(false);
                onImport();
              }}
            >
              Add document
            </button>
          </footer>
          {documentContextMenu}
        </section>
      </Popover>
      <Popover
        open={details && Boolean(selected)}
        onClose={() => setDetails(false)}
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
              key={`${selected.paper.id}:${selected.paper.updatedAt}`}
              document={selected}
              update={update}
            />
          </div>
        )}
      </Popover>
    </div>
  );
}

function DocumentDetails({
  document,
  update,
}: {
  document: PaperWithRevision;
  update: (
    paper: ResearchPaper,
    patch: Partial<ResearchPaper>,
  ) => Promise<void>;
}) {
  const { paper } = document;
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
    </div>
  );
}
