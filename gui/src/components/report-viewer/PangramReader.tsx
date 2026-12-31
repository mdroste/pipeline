// The Pangram Check report: the paper itself, with the passages Pangram
// labeled marked in place. Contents gives each section's shares, and the bar
// above the text gives the paper's and switches the marks. AI-generated text
// is shaded and AI-assisted text underlined, so the two differ without color.
// Every label is Pangram's; nothing here says who wrote a passage.
import {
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
import { plural } from "../../lib/format";
import type { PangramReport, PangramSegment } from "../../lib/pangramReport";
import { percent } from "../../lib/pangramReport";
import IconButton from "../../ui/IconButton";
import Notice from "../../ui/Notice";
import Popover from "../../ui/Popover";
import Tag from "../../ui/Tag";
import { Icon } from "../../ui/icons";
import ContentsPane from "./ContentsPane";
import type { OpenPassage } from "./EditsReader";
import FindBar from "./FindBar";
import {
  lineHeight,
  ReaderSettingsContext,
  useReaderSettingsState,
} from "./ReaderSettings";
import ShadedPaper from "./ShadedPaper";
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
    plural(segment.words, "word"),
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
  const [readerRef, readerWidth] = useContainerWidth<HTMLDivElement>();
  const localSettings = useReaderSettingsState(true);
  const settings = useContext(ReaderSettingsContext) ?? localSettings;
  const [contentsOpen, setContentsOpen] = useState(true);
  const [compactOpen, setCompactOpen] = useState(false);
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
  const many = sections.length > 1;
  const goTo = (index: number) => {
    setActive(index);
    if (compact) setCompactOpen(false);
    const heading = document.getElementById(sectionId(index));
    heading?.scrollIntoView({ block: "start" });
    heading?.focus({ preventScroll: true });
  };

  const share = (label: Marked, value: number) => (
    <Tag
      className="pangram-key gap-2"
      pressed={shown[label]}
      onClick={() => setShown({ ...shown, [label]: !shown[label] })}
    >
      <span aria-hidden="true" className={`pangram-swatch is-${label}`} />
      {NAMES[label]} <span className="pangram-share">{percent(value)}</span>
    </Tag>
  );
  const labeled = segments.some(marked);

  return (
    <div
      ref={readerRef}
      className={`report-reader review-reader relative flex h-full min-h-0 min-w-0 ${compact ? "reader-compact flex-col" : ""}`}
    >
      <FindBar find={find} />
      {many && (
        <ContentsPane
          compact={compact}
          open={compact ? compactOpen : contentsOpen}
          setOpen={compact ? setCompactOpen : setContentsOpen}
        >
          <table className="ui-table ui-table--rows pangram-contents">
            <thead>
              <tr>
                <th scope="col">Section</th>
                {(["generated", "assisted"] as const).map((label) => (
                  <th
                    key={label}
                    scope="col"
                    className="num"
                    title={NAMES[label]}
                  >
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
                  data-selected={index === active || undefined}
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
                  <td className="num">{percent(section.generated)}</td>
                  <td className="num">{percent(section.assisted)}</td>
                </tr>
              ))}
              {(report.unchecked ?? []).map((name) => (
                <tr key={name} className="is-unchecked">
                  <th scope="row">{name}</th>
                  <td className="num" colSpan={2}>
                    Not checked
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </ContentsPane>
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
              <IconButton
                size="sm"
                label="Previous passage"
                disabled={!passages.length}
                onClick={() => step(-1)}
              >
                <Icon name="chevron-left" />
              </IconButton>
              <span role="status">
                {!passages.length
                  ? "No passages"
                  : position < 0
                    ? plural(passages.length, "passage")
                    : `${position + 1} of ${passages.length}`}
                {segment && marked(segment) && (
                  <span className="sr-only">
                    , {NAMES[marked(segment)!]}, {facts(segment)}
                    {segment.page ? `, page ${segment.page}` : ""}
                  </span>
                )}
              </span>
              <IconButton
                size="sm"
                label="Next passage"
                disabled={!passages.length}
                onClick={() => step(1)}
              >
                <Icon name="chevron-right" />
              </IconButton>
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
              .querySelectorAll<HTMLElement>(".paper-chapter")
              .forEach((node, index) => {
                if (node.getBoundingClientRect().top <= top) at = index;
              });
            setActive(at);
          }}
        >
          <div
            ref={contentRef}
            className="report-content paper-text"
            style={
              {
                fontSize: `${(16 * settings.fontScale) / 100}px`,
                "--edit-passage-font": settings.serifReading
                  ? '"Source Serif 4", Georgia, serif'
                  : "var(--ui-font-sans)",
                lineHeight: lineHeight(settings),
                maxWidth: settings.wideReading
                  ? "calc(84ch + 6rem)"
                  : "calc(68ch + 6rem)",
              } as CSSProperties
            }
          >
            {report.placement === "returned" && (
              <Notice className="pangram-note">
                Pangram’s copy of the text reads differently from this paper, so
                this shows Pangram’s copy.
              </Notice>
            )}
            {!paragraphs.length && (
              <Notice className="pangram-note">
                Pangram gave these shares, but Pipeline couldn’t place its
                labels in the text.
              </Notice>
            )}
            <ShadedPaper
              paragraphs={paragraphs}
              mark={(index) => {
                const label = marked(segments[index]);
                return label && shown[label]
                  ? { className: `is-${label}`, title: NAMES[label] }
                  : null;
              }}
              current={current}
              passageId={passageId}
              sectionId={sectionId}
              onPassage={show}
              onOpen={onOpen}
            />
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
