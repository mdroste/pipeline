// The Deslopify report. A review whose reader judged every paragraph has a
// report of its own, `ReadingReader`. In the ones before those, marked
// sentences are `MarkCard`s with versions to pick from, and the first ones show
// each accepted edit as a card with the passage's changes marked, a reason, and
// Accept or Skip. It draws the structured edit list, so the text it copies is
// the exact replacement, and it shares the report reader's header, contents,
// find bar and reading settings.
import {
  Fragment,
  lazy,
  Suspense,
  useCallback,
  useContext,
  useId,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import useContainerWidth from "../../hooks/useContainerWidth";
import { useFindBar } from "../../hooks/useFindBar";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import { copyText } from "../../lib/clipboard";
import {
  editDecision,
  editName,
  editPieces,
  editPlace,
  type EditVerdict,
} from "../../lib/editPresentation";
import type { ReportNavigationEntry } from "../../lib/reportNavigation";
import type { DocumentEdit, EditChange, EditSet } from "../../lib/reviewTypes";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import useFindingNotes from "../report-workspace/useFindingNotes";
import { InlineMathText } from "./CompactMarkdown";
import FindBar from "./FindBar";
import FindingHeader from "./FindingHeader";
import MarkCard, { type OwnBox } from "./MarkCard";
import type { LoadSource } from "./ParagraphCard";
import MarkOverview, { type MarkFilter } from "./MarkOverview";
import {
  ReaderSettingsContext,
  useReaderSettingsState,
} from "./ReaderSettings";
import ReportContents from "./ReportContents";
import "./reviewReader.css";
import "./revisionPriorities.css";
import "./editsReader.css";

/** Opens a passage in Sources; `edit` names the card to come back to. */
export type OpenPassage = (
  passage: { page?: number; quote: string },
  edit?: number,
) => void;

// Only reviews whose reader judged every paragraph need it.
const ReadingReader = lazy(() => import("./ReadingReader"));

const NO_FINDINGS = new Map<string, never>();
const QUESTIONS = "questions";
const REPEATS = "repeats";

/** A place in the document, as a link when Sources can show it. */
function Place({
  label,
  onOpen,
  className = "",
}: {
  label: string;
  onOpen?: () => void;
  className?: string;
}) {
  if (!label) return null;
  return onOpen ? (
    <button
      type="button"
      className={`edit-place ${className}`}
      onClick={onOpen}
    >
      {label}
    </button>
  ) : (
    <span className={className}>{label}</span>
  );
}

/** Text from the document, keeping the spaces around it that a formula's
 *  renderer drops. */
function Source({ text }: { text: string }) {
  return (
    <>
      {/^\s/.test(text) && " "}
      <InlineMathText text={text} verbatim />
      {/\s$/.test(text) && " "}
    </>
  );
}

function Passage({
  edit,
  verdict,
}: {
  edit: Pick<EditChange, "original" | "replacement">;
  verdict: EditVerdict;
}) {
  const pieces = useMemo(() => editPieces(edit), [edit]);
  // A decided edit shows only the text that decision keeps.
  if (verdict === "accept" && edit.replacement)
    return (
      <blockquote className="edit-passage">
        <Source text={edit.replacement} />
      </blockquote>
    );
  if (verdict === "reject")
    return (
      <blockquote className="edit-passage">
        <Source text={edit.original} />
      </blockquote>
    );
  if (!pieces)
    return (
      <>
        <div className="edit-version">Original</div>
        <blockquote className="edit-passage edit-original">
          <Source text={edit.original} />
        </blockquote>
        <div className="edit-version">Suggested</div>
        <blockquote className="edit-passage edit-suggested">
          <Source text={edit.replacement ?? ""} />
        </blockquote>
      </>
    );
  return (
    <blockquote className="edit-passage">
      {pieces.map((piece, index) =>
        piece.type === "same" ? (
          <Source key={index} text={piece.text} />
        ) : (
          <Fragment key={index}>
            {piece.type === "del" ? (
              <del>
                <InlineMathText text={piece.text} verbatim />
              </del>
            ) : (
              <ins>
                <InlineMathText text={piece.text} verbatim />
              </ins>
            )}{" "}
          </Fragment>
        ),
      )}
    </blockquote>
  );
}

function EditCard({
  edit,
  number,
  total,
  id,
  verdict,
  companions,
  ready,
  onOpen,
  onDecide,
}: {
  edit: DocumentEdit;
  number: number;
  total: number;
  id: string;
  verdict: EditVerdict;
  /** The edits accepted with this one, by number and anchor. */
  companions: { number: number; href: string }[];
  /** Saved decisions have loaded, so a new one can't overwrite them. */
  ready: boolean;
  onOpen?: OpenPassage;
  onDecide: (verdict: EditVerdict) => void;
}) {
  const kept = [
    ...new Map(
      (edit.retained ?? []).flatMap((passage) =>
        passage.page ? [[passage.page, passage] as const] : [],
      ),
    ).values(),
  ];
  return (
    <article
      className="edit-card"
      aria-label={`Edit ${number}, ${editName(edit)}`}
      data-verdict={verdict || undefined}
    >
      <FindingHeader
        id={id}
        position={`Edit ${number} of ${total}`}
        topic={
          [edit.kind, edit.optional ? "Optional" : ""]
            .filter(Boolean)
            .join(" · ") || undefined
        }
        title={edit.title ? <InlineMathText text={edit.title} /> : undefined}
        actions={
          <Place
            label={editPlace(edit) || "Show in document"}
            onOpen={
              onOpen &&
              (() => onOpen({ page: edit.page, quote: edit.original }, number))
            }
          />
        }
      />
      <Passage edit={edit} verdict={verdict} />
      {edit.more?.map((change, index) => (
        <div key={index} className="edit-more">
          <div className="edit-more-head">
            <Place
              label={editPlace(change) || "Show in document"}
              onOpen={
                onOpen &&
                (() =>
                  onOpen({ page: change.page, quote: change.original }, number))
              }
            />
            {change.replacement && (
              <Button
                size="sm"
                variant="quiet"
                aria-label={`Copy new text for ${editPlace(change)}`}
                onClick={() => void copyText(change.replacement!, "new text")}
              >
                Copy
              </Button>
            )}
          </div>
          <Passage edit={change} verdict={verdict} />
        </div>
      ))}
      {(kept.length > 0 || companions.length > 0) && (
        <p className="edit-links">
          {kept.length > 0 && (
            <span>
              Also said on{" "}
              {kept.map((passage, index) => (
                <Fragment key={passage.page}>
                  {index > 0 && ", "}
                  <Place
                    label={`p. ${passage.page}`}
                    onOpen={
                      onOpen &&
                      (() =>
                        onOpen(
                          { page: passage.page, quote: passage.text },
                          number,
                        ))
                    }
                  />
                </Fragment>
              ))}
            </span>
          )}
          {companions.map((companion) => (
            <a key={companion.number} href={companion.href}>
              Goes with edit {companion.number}
            </a>
          ))}
        </p>
      )}
      <p className="edit-reason">
        <InlineMathText text={edit.reason} />
      </p>
      <div className="edit-actions">
        <Button
          size="sm"
          variant={verdict ? "default" : "primary"}
          aria-pressed={verdict === "accept"}
          disabled={!ready}
          onClick={() => onDecide(verdict === "accept" ? "" : "accept")}
        >
          {verdict === "accept" ? "Accepted" : "Accept"}
        </Button>
        <Button
          size="sm"
          aria-pressed={verdict === "reject"}
          disabled={!ready}
          onClick={() => onDecide(verdict === "reject" ? "" : "reject")}
        >
          {verdict === "reject" ? "Skipped" : "Skip"}
        </Button>
        {edit.replacement && (
          <Button
            size="sm"
            variant="quiet"
            onClick={() => void copyText(edit.replacement!, "new text")}
          >
            Copy new text
          </Button>
        )}
      </div>
    </article>
  );
}

export function Repeats({
  id,
  set,
  onOpen,
  linkTo,
}: {
  id: string;
  set: EditSet;
  onOpen?: OpenPassage;
  /** The edit with this ID, by number and anchor. */
  linkTo: (id: string) => { number: number; href: string } | undefined;
}) {
  if (!set.repeats?.length) return null;
  return (
    <section
      id={id}
      className="reader-priorities"
      aria-label="Repeated sentences"
    >
      <div className="reader-priorities-title">Repeated sentences</div>
      <ul>
        {set.repeats.map((row) => {
          const edit = row.edit ? linkTo(row.edit) : undefined;
          return (
            <li key={row.text} className="edit-repeat">
              <span>
                <InlineMathText text={row.text} verbatim />
                {!!row.following && (
                  <span className="edit-repeat-more">
                    {" "}
                    and the next{" "}
                    {row.following === 1
                      ? "sentence"
                      : `${row.following} sentences`}
                  </span>
                )}
              </span>
              <span className="edit-repeat-count">{row.count} times</span>
              {!!row.pages?.length && (
                <span className="edit-repeat-pages">
                  {[...new Set(row.pages)].map((page) => (
                    <Place
                      key={page}
                      label={`p. ${page}`}
                      onOpen={
                        onOpen && (() => onOpen({ page, quote: row.text }))
                      }
                    />
                  ))}
                </span>
              )}
              {edit && (
                <a className="edit-repeat-link" href={edit.href}>
                  Edit {edit.number}
                </a>
              )}
            </li>
          );
        })}
      </ul>
    </section>
  );
}

interface Props {
  set: EditSet;
  runId: string | null;
  onOpen?: OpenPassage;
  notice?: ReactNode;
  /** The project's LaTeX, for a review whose reader judged every paragraph. */
  loadSource?: LoadSource;
  /** Opens the paragraph of an edit there. */
  onSource?: (edit: DocumentEdit) => void;
  latexControl?: ReactNode;
}

export default function EditsReader(props: Props) {
  const { reading } = props.set;
  return reading ? (
    <Suspense fallback={<Spinner label="Loading report…" />}>
      <ReadingReader {...props} reading={reading} />
    </Suspense>
  ) : (
    <EditList {...props} />
  );
}

function EditList({ set, runId, onOpen, notice }: Props) {
  const instance = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const prefix = `edits-${instance}-`;
  const contentRef = useRef<HTMLDivElement>(null);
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
  const topicOrder = useState(false);
  const [active, setActive] = useState<string | null>(null);

  const notes = useFindingNotes(runId);
  const { annotations, setVerdicts, setChoice, error } = notes;
  const verdictOf = (id: string): EditVerdict => {
    const status = annotations[id]?.status;
    return status === "accept" || status === "reject" ? status : "";
  };
  // Boxes for own wording, by edit. Unlike what is typed they aren't saved.
  const [boxes, setBoxes] = useState<Record<string, OwnBox>>({});
  const setBox = useCallback(
    (id: string, box: OwnBox) => setBoxes((prev) => ({ ...prev, [id]: box })),
    [],
  );
  const { edits } = set;
  const verdicts = edits.map((edit) => verdictOf(edit.id));
  // Only reviews that mark sentences offer versions of them.
  const marks = !!set.sections;
  const [filter, setFilter] = useState<MarkFilter>(() =>
    marks && edits.some((edit) => !edit.optional) ? "strong" : "all",
  );
  const shown = useMemo(
    () => edits.map((edit) => filter === "all" || !edit.optional),
    [edits, filter],
  );
  const shownCount = shown.filter(Boolean).length;
  const decidedCount = verdicts.filter(
    (verdict, index) => verdict && shown[index],
  ).length;

  // Find wraps matches in the page React drew, so a card that changes after a
  // search is mounted afresh rather than compared with the marked page.
  const signature = `${filter}:${verdicts.join()}`;
  const find = useFindBar(contentRef, signature);
  const [mount, setMount] = useState({
    signature,
    key: 0,
    mutations: find.mutations,
  });
  let contentKey = mount.key;
  if (mount.signature !== signature) {
    contentKey = find.mutations === mount.mutations ? mount.key : mount.key + 1;
    setMount({ signature, key: contentKey, mutations: find.mutations });
  }
  const findRequest = settings.findRequest;
  const [seenFind, setSeenFind] = useState(findRequest);
  if (findRequest !== seenFind) {
    setSeenFind(findRequest);
    find.setOpen(true);
  }

  const contents = useMemo<ReportNavigationEntry[]>(
    () => [
      ...edits.flatMap((edit, index) =>
        shown[index]
          ? [
              {
                kind: "issue" as const,
                level: 0 as const,
                number: String(index + 1),
                text: editName(edit),
                id: String(index + 1),
                start: -1,
              },
            ]
          : [],
      ),
      ...(marks && set.repeats?.length
        ? [
            {
              kind: "heading" as const,
              level: 2,
              text: "Repeated sentences",
              id: REPEATS,
              hasProse: true,
              start: -1,
            },
          ]
        : []),
      ...(set.questions?.length
        ? [
            {
              kind: "heading" as const,
              level: 2,
              text: "Questions for you",
              id: QUESTIONS,
              hasProse: true,
              start: -1,
            },
          ]
        : []),
    ],
    [edits, shown, marks, set.repeats, set.questions],
  );
  const decided = new Map(
    verdicts.flatMap((verdict, index) =>
      verdict ? [[String(index + 1), verdict] as const] : [],
    ),
  );
  const compact = readerWidth !== null && readerWidth < 760;
  const numbers = new Map(edits.map((edit, index) => [edit.id, index + 1]));
  const linkTo = (id: string) => {
    const number = numbers.get(id);
    return number && shown[number - 1]
      ? { number, href: `#${prefix}${number}` }
      : undefined;
  };

  const repeats = (
    <Repeats
      id={`${prefix}${REPEATS}`}
      set={set}
      onOpen={onOpen}
      linkTo={linkTo}
    />
  );

  return (
    <div
      ref={readerRef}
      className={`report-reader review-reader relative flex h-full min-h-0 min-w-0 ${compact ? "reader-compact flex-col" : ""}`}
      onClickCapture={(event) => {
        const href =
          event.target instanceof Element
            ? event.target.closest("a[href^='#']")?.getAttribute("href")
            : null;
        if (!href) return;
        // Never let a fragment navigate the app's own router.
        event.preventDefault();
        const target = Array.from(
          contentRef.current?.querySelectorAll<HTMLElement>("[id]") ?? [],
        ).find((node) => node.id === href.slice(1));
        if (!target) return;
        setActive(target.id);
        if (compact) setCompactOpen(false);
        target.scrollIntoView({ block: "start" });
        target.tabIndex = -1;
        target.focus({ preventScroll: true });
      }}
    >
      <FindBar find={find} />
      <ReportContents
        index={NO_FINDINGS}
        topicOrder={topicOrder}
        compact={compact}
        contents={contents}
        contentsToggle={contentsToggle}
        outlineVisible={compact ? compactOpen : contentsOpen}
        outlineId={`${prefix}contents`}
        setCompactContentsOpen={setCompactOpen}
        contentsWidth={contentsWidth}
        hideContents={() => {
          if (compact) setCompactOpen(false);
          else setContentsOpen(false);
          requestAnimationFrame(() => contentsToggle.current?.focus());
        }}
        anchorPrefix={prefix}
        activeAnchor={active ?? `${prefix}1`}
        setContentsWidth={setContentsWidth}
        contentsOpen={contentsOpen}
        setContentsOpen={setContentsOpen}
        heading="Edits"
        summary={
          decidedCount ? `${decidedCount} of ${shownCount} decided` : undefined
        }
        decided={decided}
      />
      <div
        className="min-h-0 min-w-0 flex-1 overflow-y-auto"
        onScroll={(event) => {
          const viewport = event.currentTarget;
          const top =
            viewport.getBoundingClientRect().top +
            Math.min(96, viewport.clientHeight / 4);
          let current = `${prefix}1`;
          for (const header of viewport.querySelectorAll<HTMLElement>(
            `.reader-finding, #${prefix}${QUESTIONS}${marks ? `, #${prefix}${REPEATS}` : ""}`,
          )) {
            if (header.getBoundingClientRect().top > top) break;
            current = header.id;
          }
          setActive(current);
        }}
      >
        <div
          key={contentKey}
          ref={contentRef}
          className="report-content"
          style={
            {
              fontSize: `${(16 * settings.fontScale) / 100}px`,
              "--edit-passage-font": settings.serifReading
                ? '"Source Serif 4", Georgia, serif'
                : "var(--ui-font-sans)",
              "--report-unit": `${settings.fontScale / 100}px`,
              lineHeight: settings.relaxedLeading ? 1.7 : 1.5,
              maxWidth: settings.wideReading
                ? "calc(84ch + 6rem)"
                : "calc(68ch + 6rem)",
            } as CSSProperties
          }
        >
          {notice}
          {error && (
            <Notice
              tone="error"
              role="alert"
              className="mb-4"
              title={
                error.operation === "load"
                  ? "Couldn't load your decisions."
                  : "Couldn't save your decisions."
              }
              action={
                <Button size="sm" onClick={notes.retry}>
                  Retry
                </Button>
              }
            >
              {error.message}
            </Notice>
          )}
          {!marks && repeats}
          {edits.length === 0 && (
            <p className="text-ink-muted">
              {marks
                ? "No sentence sounded like a language model wrote it."
                : "The editors read the document and found no edits worth making."}
            </p>
          )}
          {marks && (
            <MarkOverview set={set} filter={filter} onFilter={setFilter} />
          )}
          {marks &&
            edits.map(
              (edit, index) =>
                shown[index] && (
                  <MarkCard
                    key={edit.id}
                    edit={edit}
                    number={index + 1}
                    id={`${prefix}${index + 1}`}
                    choice={annotations[edit.id]}
                    box={boxes[edit.id]}
                    ready={notes.loaded}
                    onOpen={onOpen}
                    onDecide={setChoice}
                    onBox={setBox}
                  />
                ),
            )}
          {/* The marks come first; these are for once they are decided. */}
          {marks && repeats}
          {(marks ? [] : edits).map((edit, index) => (
            <EditCard
              key={edit.id}
              edit={edit}
              number={index + 1}
              total={edits.length}
              id={`${prefix}${index + 1}`}
              verdict={verdicts[index]}
              companions={(edit.requires ?? []).flatMap(
                (id) => linkTo(id) ?? [],
              )}
              ready={notes.loaded}
              onOpen={onOpen}
              onDecide={(verdict) =>
                setVerdicts(editDecision(edits, verdictOf, edit.id, verdict))
              }
            />
          ))}
          {!!set.questions?.length && (
            <section aria-labelledby={`${prefix}${QUESTIONS}`}>
              <h2 id={`${prefix}${QUESTIONS}`}>Questions for you</h2>
              {set.questions.map((item) => (
                <article key={item.original} className="edit-question">
                  <Place
                    label={editPlace(item) || "Show in document"}
                    onOpen={
                      onOpen &&
                      (() => onOpen({ page: item.page, quote: item.original }))
                    }
                  />
                  <blockquote className="edit-passage">
                    <Source text={item.original} />
                  </blockquote>
                  <p>
                    <InlineMathText text={item.question} />
                  </p>
                </article>
              ))}
            </section>
          )}
        </div>
      </div>
    </div>
  );
}
