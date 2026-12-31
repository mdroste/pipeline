// The list beside a review's sources: the document, its figures and tables,
// every saved file, then the reviewers.
import { useRef, type ReactNode } from "react";
import IconButton from "../../ui/IconButton";
import SectionHeading from "../../ui/SectionHeading";
import { Icon } from "../../ui/icons";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import type { RunExhibit, RunManifest } from "../../lib/artifactTypes";
import { ClosedList } from "../report-viewer/ContentsPane";
import ResizeHandle from "../ResizeHandle";
import SourceRow from "./SourceRow";
import {
  FIGURES,
  FILES,
  TABLES,
  paperSelection,
  reviewerFile,
  type Reviewer,
  type SourcesPlace,
} from "./sources";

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
  const rail = useRef<HTMLButtonElement>(null);
  if (!open)
    return (
      <ClosedList
        ref={rail}
        // A Markdown source has a "Show contents" rail of its own beside it.
        label="Show sources list"
        onOpen={() => setOpen(true)}
      />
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
              <SourceRow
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
              <SourceRow
                label="Figures"
                count={figures}
                selected={shown("figure")}
                onClick={() => onSelect(FIGURES)}
              />
            )}
            {paper && tables !== 0 && (
              <SourceRow
                label="Tables"
                count={tables}
                selected={shown("table")}
                onClick={() => onSelect(TABLES)}
              />
            )}
            <SourceRow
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
            onClick={() => {
              setOpen(false);
              requestAnimationFrame(() => rail.current?.focus());
            }}
          >
            <Icon name="chevron-left" size="sm" />
          </IconButton>
        </div>
        {reviewers.length > 0 && (
          <section aria-label="Reviewers">
            <SectionHeading level={3} look="label" className="mb-1.5 px-2">
              Reviewers
            </SectionHeading>
            <List>
              {reviewers.map((reviewer) => (
                <SourceRow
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
