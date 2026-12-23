// The Pangram Check report: the paper itself, with the passages Pangram
// labeled marked in place. Contents gives each section's shares, and the bar
// above the text gives the paper's and switches the marks. AI-generated text
// is shaded and AI-assisted text underlined, so the two differ without color.
// Every label is Pangram's; nothing here says who wrote a passage.
import {
  Fragment,
  useContext,
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
} from "react";
import useContainerWidth from "../../hooks/useContainerWidth";
import { useFindBar } from "../../hooks/useFindBar";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import type { PangramReport, PangramSegment } from "../../lib/pangramReport";
import { percent } from "../../lib/pangramReport";
import Button from "../../ui/Button";
import IconButton from "../../ui/IconButton";
import Popover from "../../ui/Popover";
import { Icon } from "../../ui/icons";
import ResizeHandle from "../ResizeHandle";
import { InlineMathText } from "./CompactMarkdown";
import type { OpenPassage } from "./EditsReader";
import FindBar from "./FindBar";
import {
  ReaderSettingsContext,
  useReaderSettingsState,
} from "./ReaderSettings";
import "./reviewReader.css";
import "./pangramReader.css";

type Marked = "generated" | "assisted";
const NAMES: Record<Marked, string> = {
  generated: "AI-generated",
  assisted: "AI-assisted",
};
const marked = (segment?: PangramSegment): Marked | null =>
  segment?.label === "generated" || segment?.label === "assisted"
    ? segment.label
    : null;

function facts(segment: PangramSegment) {
  return [
    segment.confidence &&
      `${segment.confidence[0].toUpperCase()}${segment.confidence.slice(1)} confidence`,
    `${segment.words.toLocaleString()} ${segment.words === 1 ? "word" : "words"}`,
  ]
    .filter(Boolean)
    .join(" · ");
}

export default function PangramReader({
  report,
  onOpen,
}: {
  report: PangramReport;
  onOpen?: OpenPassage;
}) {
  const instance = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const contentRef = useRef<HTMLDivElement>(null);
  const viewportRef = useRef<HTMLDivElement>(null);
  const contentsToggle = useRef<HTMLButtonElement>(null);
  const [readerRef, readerWidth] = useContainerWidth<HTMLDivElement>();
  const localSettings = useReaderSettingsState(true);
  const settings = useContext(ReaderSettingsContext) ?? localSettings;
  const [contentsOpen, setContentsOpen] = useState(true);
  const [compactOpen, setCompactOpen] = useState(false);
  const [contentsWidth, setContentsWidth] = usePersistentPanelWidth(
    "pipeline.ui.reportContentsWidth",
    240,
    184,
    360,
  );
  const [shown, setShown] = useState({ generated: true, assisted: true });
  const [active, setActive] = useState(0);
  // The passage the arrows are at, and whether its details are open.
  const [current, setCurrent] = useState<number | null>(null);
  const [open, setOpen] = useState(false);
  const [point, setPoint] = useState<{ x: number; y: number } | null>(null);
  const anchor = useRef<HTMLElement | null>(null);

  const { segments, sections, paragraphs } = report;
  // The passages in order, as far as the switches show them. One with no text
  // on the page has nowhere to go to.
  const passages = useMemo(() => {
    const drawn = new Set(
      paragraphs.flatMap(({ pieces }) => pieces.map(({ segment }) => segment)),
    );
    return segments.flatMap((segment, index) => {
      const label = marked(segment);
      return label && shown[label] && drawn.has(index) ? [index] : [];
    });
  }, [paragraphs, segments, shown]);
  const position = current === null ? -1 : passages.indexOf(current);
  const segment = position >= 0 ? segments[passages[position]] : undefined;

  const find = useFindBar(contentRef, `${shown.generated}:${shown.assisted}`);
  const findRequest = settings.findRequest;
  const [seenFind, setSeenFind] = useState(findRequest);
  if (findRequest !== seenFind) {
    setSeenFind(findRequest);
    find.setOpen(true);
  }

  const passageId = (index: number) => `${instance}-passage-${index}`;
  const sectionId = (index: number) => `${instance}-section-${index}`;
  const show = (index: number, at: { x: number; y: number } | null) => {
    anchor.current = document.getElementById(passageId(index));
    setPoint(at);
    setCurrent(index);
    setOpen(true);
  };
  const step = (by: 1 | -1) => {
    if (!passages.length) return;
    // From a passage the switches hid, go on from where it was.
    const from =
      position >= 0
        ? position
        : current === null
          ? by === 1
            ? -1
            : 0
          : passages.filter((index) => index < current).length -
            (by === 1 ? 1 : 0);
    const next = passages[(from + by + passages.length) % passages.length];
    document
      .getElementById(passageId(next))
      ?.scrollIntoView({ block: "center" });
    show(next, null);
  };
  // A hidden passage has no details to show.
  useEffect(() => {
    if (open && position < 0) setOpen(false);
  }, [open, position]);

  const compact = readerWidth !== null && readerWidth < 760;
  const outline = compact ? compactOpen : contentsOpen;
  const many = sections.length > 1;
  const goTo = (index: number) => {
    setActive(index);
    if (compact) setCompactOpen(false);
    const heading = document.getElementById(sectionId(index));
    heading?.scrollIntoView({ block: "start" });
    heading?.focus({ preventScroll: true });
  };

  let chapter = -1;
  let heading = "";
  const started = new Set<number>();
  const body = paragraphs.map((paragraph, index) => {
    const opens =
      index === 0 || paragraphs[index - 1].chapter !== paragraph.chapter;
    if (opens) chapter += 1;
    const title = paragraph.section || paragraph.chapter || "";
    const titled = !!title && (opens || title !== heading);
    heading = title;
    return (
      <Fragment key={index}>
        {(titled || opens) && (
          <h2
            id={opens ? sectionId(chapter) : undefined}
            tabIndex={-1}
            className={opens ? "pangram-chapter" : "pangram-section"}
          >
            <span>{title}</span>
            {paragraph.page && onOpen && (
              <button
                type="button"
                className="edit-place"
                onClick={() =>
                  onOpen({
                    page: paragraph.page,
                    quote: paragraph.pieces[0]?.text ?? "",
                  })
                }
              >
                p. {paragraph.page}
              </button>
            )}
          </h2>
        )}
        <p className={paragraph.footnote ? "pangram-footnote" : undefined}>
          {paragraph.pieces.map((piece, at) => {
            const of =
              piece.segment === undefined ? undefined : segments[piece.segment];
            const label = marked(of);
            const text = <InlineMathText text={piece.text} verbatim />;
            // A formula's renderer drops the spaces around a passage. They
            // belong to neither passage, so they stay outside the mark.
            const before = /^\s/.test(piece.text) && " ";
            const after = /\s$/.test(piece.text) && " ";
            if (!of || !label || !shown[label])
              return (
                <Fragment key={at}>
                  {before}
                  {text}
                  {after}
                </Fragment>
              );
            const segmentIndex = piece.segment!;
            const first = !started.has(segmentIndex);
            started.add(segmentIndex);
            return (
              <Fragment key={at}>
                {before}
                <mark
                  id={first ? passageId(segmentIndex) : undefined}
                  className={`pangram-passage is-${label}`}
                  data-current={segmentIndex === current || undefined}
                  title={NAMES[label]}
                  onClick={(event) => {
                    // Selecting text to copy isn't a click on the passage.
                    if (window.getSelection()?.toString()) return;
                    show(segmentIndex, { x: event.clientX, y: event.clientY });
                  }}
                >
                  {text}
                </mark>
                {after}
              </Fragment>
            );
          })}
        </p>
      </Fragment>
    );
  });

  const share = (label: Marked, value: number) => (
    <button
      type="button"
      className="pangram-key"
      aria-pressed={shown[label]}
      onClick={() => setShown({ ...shown, [label]: !shown[label] })}
    >
      <span aria-hidden="true" className={`pangram-swatch is-${label}`} />
      {NAMES[label]} <span className="pangram-share">{percent(value)}</span>
    </button>
  );
  const labeled = segments.some(marked);

  return (
    <div
      ref={readerRef}
      className={`report-reader review-reader relative flex h-full min-h-0 min-w-0 ${compact ? "reader-compact flex-col" : ""}`}
    >
      <FindBar find={find} />
      {compact && many && (
        <button
          ref={contentsToggle}
          type="button"
          aria-expanded={compactOpen}
          onClick={() => setCompactOpen(!compactOpen)}
          className="reader-contents-toggle"
        >
          Contents <span aria-hidden="true">{compactOpen ? "−" : "+"}</span>
        </button>
      )}
      {!compact && many && !contentsOpen && (
        <IconButton
          size="sm"
          label="Show contents"
          className="absolute left-2 top-2 z-10"
          onClick={() => setContentsOpen(true)}
        >
          <Icon name="chevron-right" className="h-3.5 w-3.5" />
        </IconButton>
      )}
      {many && outline && (
        <nav
          aria-label="Table of contents"
          className={`toc-nav relative ${compact ? "toc-compact" : ""}`}
          style={{ width: compact ? "100%" : contentsWidth }}
        >
          <table className="pangram-contents">
            <thead>
              <tr>
                <th scope="col">
                  <span className="flex items-center gap-1">
                    Contents
                    {!compact && (
                      <IconButton
                        size="sm"
                        label="Hide contents"
                        onClick={() => setContentsOpen(false)}
                      >
                        <Icon name="chevron-left" className="h-3.5 w-3.5" />
                      </IconButton>
                    )}
                  </span>
                </th>
                {(["generated", "assisted"] as const).map((label) => (
                  <th key={label} scope="col" title={NAMES[label]}>
                    <span
                      aria-hidden="true"
                      className={`pangram-swatch is-${label}`}
                    />
                    <span className="sr-only">{NAMES[label]}</span>
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {sections.map((section, index) => (
                <tr
                  key={index}
                  data-current={index === active || undefined}
                  onClick={() => goTo(index)}
                >
                  <th scope="row">
                    <button
                      type="button"
                      aria-current={index === active ? "location" : undefined}
                      onClick={(event) => {
                        event.stopPropagation();
                        goTo(index);
                      }}
                    >
                      {section.name || "Opening"}
                    </button>
                  </th>
                  <td>{percent(section.generated)}</td>
                  <td>{percent(section.assisted)}</td>
                </tr>
              ))}
              {(report.unchecked ?? []).map((name) => (
                <tr key={name} className="is-unchecked">
                  <th scope="row">{name}</th>
                  <td colSpan={2}>Not checked</td>
                </tr>
              ))}
            </tbody>
          </table>
          {!compact && (
            <ResizeHandle
              currentWidth={contentsWidth}
              defaultWidth={240}
              label="Resize contents"
              min={184}
              max={360}
              onResize={setContentsWidth}
            />
          )}
        </nav>
      )}
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <div className="pangram-bar">
          {labeled || !paragraphs.length ? (
            <>
              {share("generated", report.generated)}
              {share("assisted", report.assisted)}
              <span className="pangram-human">
                Human-written{" "}
                <span className="pangram-share">{percent(report.human)}</span>
              </span>
            </>
          ) : (
            <span>
              Pangram labeled all {report.words.toLocaleString()} words
              human-written.
            </span>
          )}
          {labeled && paragraphs.length > 0 && (
            <span className="pangram-steps">
              <Button
                size="sm"
                aria-label="Previous passage"
                disabled={!passages.length}
                onClick={() => step(-1)}
              >
                <Icon name="chevron-left" size="sm" />
              </Button>
              <span role="status">
                {!passages.length
                  ? "No passages"
                  : position < 0
                    ? `${passages.length} ${passages.length === 1 ? "passage" : "passages"}`
                    : `${position + 1} of ${passages.length}`}
                {segment && marked(segment) && (
                  <span className="sr-only">
                    , {NAMES[marked(segment)!]}, {facts(segment)}
                    {segment.page ? `, page ${segment.page}` : ""}
                  </span>
                )}
              </span>
              <Button
                size="sm"
                aria-label="Next passage"
                disabled={!passages.length}
                onClick={() => step(1)}
              >
                <Icon name="chevron-right" size="sm" />
              </Button>
            </span>
          )}
        </div>
        <div
          ref={viewportRef}
          className="min-h-0 min-w-0 flex-1 overflow-y-auto"
          onScroll={(event) => {
            const viewport = event.currentTarget;
            const top =
              viewport.getBoundingClientRect().top +
              Math.min(96, viewport.clientHeight / 4);
            let at = 0;
            viewport
              .querySelectorAll<HTMLElement>(".pangram-chapter")
              .forEach((node, index) => {
                if (node.getBoundingClientRect().top <= top) at = index;
              });
            setActive(at);
          }}
        >
          <div
            ref={contentRef}
            className="report-content pangram-text"
            style={
              {
                fontSize: `${(16 * settings.fontScale) / 100}px`,
                "--edit-passage-font": settings.serifReading
                  ? '"Source Serif 4", Georgia, serif'
                  : "var(--ui-font-sans)",
                lineHeight: settings.relaxedLeading ? 1.75 : 1.55,
                maxWidth: settings.wideReading
                  ? "calc(84ch + 6rem)"
                  : "calc(68ch + 6rem)",
              } as CSSProperties
            }
          >
            {report.placement === "returned" && (
              <p className="pangram-note">
                Pangram’s copy of the text reads differently from this paper, so
                this shows Pangram’s copy.
              </p>
            )}
            {!paragraphs.length && (
              <p className="pangram-note">
                Pangram gave these shares, but Pipeline couldn’t place its
                labels in the text.
              </p>
            )}
            {body}
          </div>
        </div>
      </div>
      <Popover
        open={open && !!segment}
        onClose={() => setOpen(false)}
        anchorRef={anchor}
        anchorPoint={point}
        autoFocus={false}
        label="Passage details"
        width={280}
        className="pangram-details"
      >
        {segment && marked(segment) && (
          <>
            <strong>{NAMES[marked(segment)!]}</strong>
            <p>{facts(segment)}</p>
            {segment.page && onOpen && (
              <button
                type="button"
                className="edit-place"
                onClick={() => {
                  setOpen(false);
                  onOpen({
                    page: segment.page,
                    quote:
                      paragraphs
                        .flatMap(({ pieces }) => pieces)
                        .find((piece) => piece.segment === current)?.text ?? "",
                  });
                }}
              >
                Show on p. {segment.page}
              </button>
            )}
          </>
        )}
      </Popover>
    </div>
  );
}
