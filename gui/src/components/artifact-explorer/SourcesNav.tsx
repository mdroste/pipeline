// The list beside a review's sources: the document, its figures and tables,
// every saved file, then the reviewers.
import type { ReactNode } from "react";
import IconButton from "../../ui/IconButton";
import Tooltip from "../../ui/Tooltip";
import { Icon } from "../../ui/icons";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import type { RunExhibit, RunManifest } from "../../lib/artifactTypes";
import ResizeHandle from "../ResizeHandle";
import {
  FIGURES,
  FILES,
  TABLES,
  paperSelection,
  reviewerFile,
  type Reviewer,
  type SourcesPlace,
} from "./sources";

function Row({
  selected,
  label,
  count,
  onClick,
}: {
  selected: boolean;
  label: string;
  count?: number;
  onClick: () => void;
}) {
  return (
    <li>
      <button
        type="button"
        onClick={onClick}
        aria-current={selected ? "page" : undefined}
        title={label}
        className={`flex w-full items-baseline gap-2 rounded px-2 py-1.5 text-left text-ui-label transition-colors ${
          selected ? "ui-selected" : "text-ink-muted hover:bg-hover"
        }`}
      >
        <span className="min-w-0 flex-1 truncate">{label}</span>
        {count !== undefined && (
          <span className="shrink-0 text-ui-meta font-normal tabular-nums text-ink-muted">
            {count}
          </span>
        )}
      </button>
    </li>
  );
}

const List = ({ children }: { children: ReactNode }) => (
  <ul className="space-y-0.5">{children}</ul>
);

export default function SourcesNav({
  open,
  setOpen,
  manifest,
  place,
  exhibits,
  reviewers,
  findingCounts,
  onSelect,
}: {
  open: boolean;
  setOpen: (open: boolean) => void;
  manifest: RunManifest;
  place: SourcesPlace;
  /** Null while the figures and tables are being listed. */
  exhibits: RunExhibit[] | null;
  reviewers: Reviewer[];
  findingCounts?: ReadonlyMap<string, number>;
  onSelect: (selection: string) => void;
}) {
  const [width, setWidth] = usePersistentPanelWidth(
    "pipeline.ui.artifactTreeWidth",
    224,
    176,
    360,
  );
  if (!open)
    return (
      <Tooltip label="Show sources list" side="right">
        <button
          type="button"
          onClick={() => setOpen(true)}
          aria-label="Show sources list"
          className="flex w-10 shrink-0 items-start justify-center border-r border-line pt-4 text-ink-muted hover:bg-sunken hover:text-ink focus-visible:-outline-offset-2"
        >
          <Icon name="folder" className="h-4 w-4" />
        </button>
      </Tooltip>
    );
  const paper = paperSelection(manifest);
  const figures = exhibits?.filter(({ kind }) => kind === "figure").length;
  const tables = exhibits?.filter(({ kind }) => kind === "table").length;
  const shown = (kind: "figure" | "table") =>
    (place.kind === "gallery" && place.exhibits === kind) ||
    (place.kind === "exhibit" && place.exhibit.kind === kind);
  return (
    <nav
      aria-label="Sources"
      style={{ width, maxWidth: "42vw" }}
      className="relative shrink-0 border-r border-line"
    >
      <div className="h-full space-y-4 overflow-y-auto p-2.5">
        {/* The first row leaves room for the button that hides the list. */}
        <div className="relative [&_li:first-child>button]:pr-9">
          <List>
            {paper && (
              <Row
                // A folder or a set of inputs is not one paper.
                label={
                  /^(?:document|latex_project)$/.test(manifest.input_mode)
                    ? "Paper"
                    : "Document"
                }
                selected={place.kind === "paper"}
                onClick={() => onSelect(paper)}
              />
            )}
            {paper && figures !== 0 && (
              <Row
                label="Figures"
                count={figures}
                selected={shown("figure")}
                onClick={() => onSelect(FIGURES)}
              />
            )}
            {paper && tables !== 0 && (
              <Row
                label="Tables"
                count={tables}
                selected={shown("table")}
                onClick={() => onSelect(TABLES)}
              />
            )}
            <Row
              label="Files"
              count={manifest.artifacts.length}
              selected={place.kind === "files" || place.kind === "file"}
              onClick={() => onSelect(FILES)}
            />
          </List>
          <IconButton
            size="sm"
            className="absolute right-0 top-0"
            label="Hide sources list"
            onClick={() => setOpen(false)}
          >
            <Icon name="chevron-left" size="sm" />
          </IconButton>
        </div>
        {reviewers.length > 0 && (
          <section aria-label="Reviewers">
            <h3 className="mb-1.5 px-2 ui-section-label">Reviewers</h3>
            <List>
              {reviewers.map((reviewer) => (
                <Row
                  key={reviewer.key}
                  label={reviewer.label}
                  count={findingCounts?.get(reviewer.key)}
                  selected={
                    place.kind === "reviewer" &&
                    place.reviewer.key === reviewer.key
                  }
                  onClick={() => onSelect(reviewerFile(reviewer))}
                />
              ))}
            </List>
          </section>
        )}
      </div>
      <ResizeHandle
        currentWidth={width}
        defaultWidth={224}
        label="Resize sources list"
        min={176}
        max={360}
        onResize={setWidth}
      />
    </nav>
  );
}
