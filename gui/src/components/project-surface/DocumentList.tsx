// The Documents page's own list: every document with a saved copy, as a quiet
// table. It shows when no document is open and after All documents; choosing
// a row opens it in the reader. The filters here also seed Lock multiple
// outputs. While reading, the title button above the reader is only a quick
// switcher.
import { useId, type ReactNode } from "react";
import { documentTypeLabel, documentTypes } from "../../lib/documentTypes";
import { relativeTime } from "../../lib/time";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import Button from "../../ui/Button";
import type { ContextMenuController } from "../../ui/ContextMenu";
import IconButton from "../../ui/IconButton";
import { Icon } from "../../ui/icons";
import SegmentedControl from "../../ui/SegmentedControl";
import EmptyState from "../../ui/EmptyState";
import Select from "../../ui/Select";
import Tag from "../../ui/Tag";
import TextField from "../../ui/TextField";
import type { DocumentFacts } from "./useDocumentFacts";

export interface DocumentFilters {
  search: string;
  type: string;
  archived: boolean;
}

export default function DocumentList({
  documents,
  total,
  openPaperId,
  facts,
  filters,
  onFilters,
  onOpen,
  menu,
  onAdd,
  lead,
  actions,
}: {
  /** Documents that pass the filters, in display order. */
  documents: PaperWithRevision[];
  /** Documents with a saved copy before filtering. */
  total: number;
  openPaperId?: string;
  facts: DocumentFacts;
  filters: DocumentFilters;
  onFilters: (filters: DocumentFilters) => void;
  onOpen: (document: PaperWithRevision) => void;
  menu: ContextMenuController<PaperWithRevision>;
  onAdd: () => void;
  /** The All documents toggle, while a document is open. */
  lead?: ReactNode;
  /** Page actions at the right of the toolbar. */
  actions: ReactNode;
}) {
  const caption = useId();
  const filtered = filters.search !== "" || filters.type !== "";
  return (
    <div className="document-list-page">
      <div className="document-toolbar">
        {lead}
        {total > 0 && (
          <>
            <SegmentedControl
              label="Document status"
              value={filters.archived ? "archived" : "current"}
              options={[
                { value: "current", label: "Current" },
                { value: "archived", label: "Archived" },
              ]}
              onChange={(status) =>
                onFilters({ ...filters, archived: status === "archived" })
              }
            />
            <div className="document-list-filters">
              <TextField
                type="search"
                label="Search documents"
                hideLabel
                placeholder="Find a document…"
                className="document-list-search"
                value={filters.search}
                onChange={(event) =>
                  onFilters({ ...filters, search: event.target.value })
                }
              />
              <Select
                label="Filter document type"
                size="sm"
                value={filters.type}
                onChange={(type) => onFilters({ ...filters, type })}
                options={[
                  { value: "", label: "All types" },
                  ...documentTypes.map((type) => ({
                    value: type.id as string,
                    label: type.label,
                  })),
                ]}
              />
            </div>
          </>
        )}
        <div className="document-toolbar-actions document-list-actions ml-auto">
          {actions}
        </div>
      </div>
      {total === 0 ? (
        <EmptyState
          title="No documents yet."
          description="Add a paper, slide deck, or other document to read it here."
          action={
            <Button variant="primary" onClick={onAdd}>
              Add document
            </Button>
          }
        />
      ) : documents.length === 0 ? (
        <EmptyState
          title={
            filtered
              ? "No matches."
              : filters.archived
                ? "No archived documents."
                : "No current documents."
          }
          action={
            filtered ? (
              <Button
                onClick={() =>
                  onFilters({
                    search: "",
                    type: "",
                    archived: filters.archived,
                  })
                }
              >
                Clear filters
              </Button>
            ) : undefined
          }
        />
      ) : (
        <table className="document-list" aria-labelledby={caption}>
          <caption id={caption} className="sr-only">
            {filters.archived ? "Archived documents" : "Documents"}
          </caption>
          <thead>
            <tr>
              <th scope="col">Title</th>
              <th scope="col">Type</th>
              <th scope="col" className="document-list-optional">
                Versions
              </th>
              <th scope="col">Last saved</th>
              <th scope="col" className="document-list-optional">
                Last review
              </th>
              <th scope="col">
                <span className="sr-only">Actions</span>
              </th>
            </tr>
          </thead>
          <tbody>
            {documents.map((document) => {
              const { paper, revision } = document;
              const review = facts.reviews?.[paper.id];
              const versions = facts.versions[paper.id];
              return (
                <tr
                  key={paper.id}
                  aria-current={paper.id === openPaperId ? "true" : undefined}
                  onClick={() => onOpen(document)}
                  onContextMenu={menu.onContextMenu(document)}
                  onKeyDown={(event) => menu.onMenuKey(document, event)}
                >
                  <td>
                    <button
                      type="button"
                      className="document-list-open"
                      onClick={(event) => {
                        event.stopPropagation();
                        onOpen(document);
                      }}
                    >
                      {paper.title}
                    </button>
                    {paper.pinned && <Tag className="ml-2">Pinned</Tag>}
                    <span
                      className="block truncate text-ui-meta text-ink-muted"
                      title={revision?.entrypoint}
                    >
                      {versions != null && (
                        <span className="document-list-compact">
                          {versions === 1
                            ? "1 version"
                            : versions + " versions"}
                          {revision?.entrypoint && " · "}
                        </span>
                      )}
                      {revision?.entrypoint}
                    </span>
                  </td>
                  <td>{documentTypeLabel(paper)}</td>
                  <td className="document-list-optional">
                    {facts.versions[paper.id] ?? ""}
                  </td>
                  <td>{relativeTime(revision?.capturedAt)}</td>
                  <td className="document-list-optional">
                    {review ? (
                      relativeTime(review)
                    ) : facts.reviews ? (
                      <span className="text-ink-muted">Not reviewed</span>
                    ) : null}
                  </td>
                  <td>
                    <IconButton
                      size="sm"
                      label={"Actions for " + paper.title}
                      aria-haspopup="menu"
                      aria-expanded={menu.target?.paper.id === paper.id}
                      onClick={(event) => {
                        event.stopPropagation();
                        menu.open(document, event.currentTarget);
                      }}
                    >
                      <Icon name="more" />
                    </IconButton>
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </div>
  );
}
