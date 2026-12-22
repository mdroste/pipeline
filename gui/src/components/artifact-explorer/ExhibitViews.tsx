// The figures or tables of the document: a gallery, and one of them whole.
import { useEffect, useRef, useState, type KeyboardEvent } from "react";
import type { RunExhibit } from "../../lib/artifactTypes";
import { htmlTablesToMarkdown } from "../../lib/htmlTables";
import { Button, IconButton, PaneToolbar, SegmentedControl } from "../../ui";
import { Icon } from "../../ui/icons";
import CompactMarkdown from "../report-viewer/CompactMarkdown";
import { CodeView } from "./ArtifactPreviews";
import ExhibitPicture from "./ExhibitPicture";
import { exhibitTitle } from "./sources";
import { hasPicture, type LoadPicture } from "./useExhibits";
import "./exhibits.css";

function Card({
  exhibit,
  load,
  onOpen,
}: {
  exhibit: RunExhibit;
  load: LoadPicture;
  onOpen: () => void;
}) {
  const page = exhibit.parts[0]?.page;
  const heading = exhibit.label || exhibit.title;
  return (
    <button
      type="button"
      onClick={onOpen}
      aria-label={exhibitTitle(exhibit)}
      className="group block min-w-0 text-left"
    >
      <span className="exhibit-paper flex aspect-[4/3] items-center justify-center overflow-hidden p-2 transition-colors group-hover:border-line-strong">
        {hasPicture(exhibit) && (
          <ExhibitPicture
            part={exhibit.parts[0]}
            alt=""
            load={load}
            thumbnail
          />
        )}
      </span>
      <span className="mt-2 flex items-baseline justify-between gap-2">
        <span className="truncate text-ui-label font-semibold text-ink">
          {heading}
        </span>
        {page && (
          <span className="shrink-0 text-ui-meta tabular-nums text-ink-muted">
            p. {page}
          </span>
        )}
      </span>
      {exhibit.label && exhibit.title && (
        <span className="line-clamp-2 text-ui-label text-ink-muted">
          {exhibit.title}
        </span>
      )}
    </button>
  );
}

export function ExhibitGallery({
  exhibits,
  load,
  onOpen,
}: {
  exhibits: RunExhibit[];
  load: LoadPicture;
  onOpen: (exhibit: RunExhibit) => void;
}) {
  const main = exhibits.filter(({ appendix }) => !appendix);
  const appendix = exhibits.filter((exhibit) => exhibit.appendix);
  // Tables typed in LaTeX have no picture, so their titles are the list.
  const pictured = exhibits.some(hasPicture);
  const list = (items: RunExhibit[]) =>
    pictured ? (
      <div className="grid grid-cols-[repeat(auto-fill,minmax(10.5rem,1fr))] items-start gap-x-4 gap-y-6">
        {items.map((exhibit) => (
          <Card
            key={exhibit.id}
            exhibit={exhibit}
            load={load}
            onOpen={() => onOpen(exhibit)}
          />
        ))}
      </div>
    ) : (
      <div>
        {items.map((exhibit) => (
          <Button
            key={exhibit.id}
            variant="quiet"
            align="start"
            block
            onClick={() => onOpen(exhibit)}
          >
            <span className="min-w-0 truncate">
              {exhibit.label && (
                <span className="font-semibold">{exhibit.label}. </span>
              )}
              {exhibit.title}
            </span>
          </Button>
        ))}
      </div>
    );
  return (
    <div className="h-full space-y-6 overflow-y-auto px-5 py-4">
      {main.length > 0 && list(main)}
      {appendix.length > 0 && (
        <section className="space-y-4">
          <h3 className="ui-section-label">Appendix</h3>
          {list(appendix)}
        </section>
      )}
    </div>
  );
}

function ExtractedTable({ text }: { text: NonNullable<RunExhibit["text"]> }) {
  if (text.format === "latex")
    return <CodeView text={text.content} relPath="table.tex" />;
  return (
    <div className="report-content !max-w-none !p-0 text-ui-label">
      <CompactMarkdown markdown={htmlTablesToMarkdown(text.content)} />
    </div>
  );
}

export function ExhibitDetail({
  exhibit,
  siblings,
  load,
  onOpen,
  onList,
  onPage,
  bare = false,
}: {
  exhibit: RunExhibit;
  siblings: RunExhibit[];
  load: LoadPicture;
  onOpen: (exhibit: RunExhibit) => void;
  onList: () => void;
  onPage: (page: number) => void;
  /** Only the exhibit, for the narrow pane beside the findings. */
  bare?: boolean;
}) {
  const [asText, setAsText] = useState(false);
  const pictured = hasPicture(exhibit);
  const showText = !!exhibit.text && (asText || !pictured);
  const index = siblings.findIndex(({ id }) => id === exhibit.id);
  const [previous, next] = [siblings[index - 1], siblings[index + 1]];
  const page = exhibit.parts[0]?.page;
  const noun = exhibit.kind;
  const pane = useRef<HTMLDivElement>(null);
  useEffect(() => {
    // Arrow keys work at once, and a new figure starts at its top.
    if (bare) return;
    pane.current?.focus({ preventScroll: true });
    pane.current?.scrollTo?.({ top: 0 });
  }, [bare, exhibit.id]);
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.target !== pane.current) return;
    const step =
      event.key === "ArrowRight"
        ? next
        : event.key === "ArrowLeft"
          ? previous
          : undefined;
    if (step) onOpen(step);
    else if (event.key === "Escape") onList();
  };
  return (
    <div className="flex h-full min-h-0 flex-col">
      {!bare && (
        <PaneToolbar>
          <Button variant="quiet" size="sm" onClick={onList}>
            <Icon name="chevron-left" size="sm" />
            All {noun}s
          </Button>
          <span className="flex-1" />
          {exhibit.text && pictured && (
            <SegmentedControl
              label={`Show this ${noun} as`}
              value={asText ? "text" : "original"}
              onChange={(value) => setAsText(value === "text")}
              options={[
                { value: "original", label: "Original" },
                { value: "text", label: "Extracted text" },
              ]}
            />
          )}
          {page && (
            <Button size="sm" onClick={() => onPage(page)}>
              Page {page}
            </Button>
          )}
          <IconButton
            size="sm"
            label={`Previous ${noun}`}
            disabled={!previous}
            onClick={() => previous && onOpen(previous)}
          >
            <Icon name="chevron-left" size="sm" />
          </IconButton>
          <IconButton
            size="sm"
            label={`Next ${noun}`}
            disabled={!next}
            onClick={() => next && onOpen(next)}
          >
            <Icon name="chevron-right" size="sm" />
          </IconButton>
        </PaneToolbar>
      )}
      <div
        ref={pane}
        tabIndex={-1}
        onKeyDown={onKeyDown}
        className="min-h-0 flex-1 overflow-y-auto outline-none"
      >
        <figure className="mx-auto max-w-5xl space-y-4 px-6 py-5">
          <figcaption className="text-ui-title font-semibold text-ink">
            {exhibitTitle(exhibit)}
          </figcaption>
          {showText && exhibit.text ? (
            <ExtractedTable text={exhibit.text} />
          ) : (
            exhibit.parts.map((part, position) => (
              <div
                key={part.rel_path ?? `${part.page}-${position}`}
                className="exhibit-paper p-3"
              >
                <ExhibitPicture
                  part={part}
                  alt={
                    exhibit.parts.length > 1
                      ? `${exhibitTitle(exhibit)}, part ${position + 1}`
                      : exhibitTitle(exhibit)
                  }
                  load={load}
                />
              </div>
            ))
          )}
          {exhibit.notes && (
            <p className="max-w-[80ch] text-ui-label leading-relaxed text-ink-muted">
              {exhibit.notes}
            </p>
          )}
        </figure>
      </div>
    </div>
  );
}
