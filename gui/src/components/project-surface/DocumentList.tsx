// The Documents page's own list: every document with a saved copy, as a quiet
// table. It shows when no document is open and after All documents; choosing
// a row opens it in the reader. The filters here also seed Lock multiple
// outputs. While reading, the title button above the reader is only a quick
// switcher.
import { useId, type MouseEvent, type ReactNode } from "react";
import { documentTypeLabel, documentTypes } from "../../lib/documentTypes";
import { relativeTime } from "../../lib/time";
import type { PaperWithRevision } from "../../lib/workbench/researchTypes";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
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
  onContextMenu,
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
  onContextMenu: (
    document: PaperWithRevision,
  ) => (event: MouseEvent<HTMLElement>) => void;
  onAdd: () => void;
  /** The All documents toggle, while a document is open. */
  lead?: ReactNode;
  /** Page actions at the right of the toolbar. */
  actions: ReactNode;
}) {
  const caption = useId();
  const filtered =
    filters.search !== "" || filters.type !== "" || filters.archived;
  return (
    <div className="document-list-page">
      <div className="document-toolbar">
        {lead}
        {total > 0 && (
          <>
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
            <Checkbox
              label="Archived"
              checked={filters.archived}
              onChange={(archived) => onFilters({ ...filters, archived })}
            />
          </>
        )}
        <div className="document-toolbar-actions ml-auto">{actions}</div>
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
          title="No matches."
          action={
            filtered ? (
              <Button
                onClick={() =>
                  onFilters({ search: "", type: "", archived: false })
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
            </tr>
          </thead>
          <tbody>
            {documents.map((document) => {
              const { paper, revision } = document;
              const review = facts.reviews?.[paper.id];
              return (
                <tr
                  key={paper.id}
                  aria-current={paper.id === openPaperId ? "true" : undefined}
                  onClick={() => onOpen(document)}
                  onContextMenu={onContextMenu(document)}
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
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </div>
  );
}
