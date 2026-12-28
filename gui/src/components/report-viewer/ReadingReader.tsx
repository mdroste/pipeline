// The report of a Deslopify review whose reader judged every paragraph. It
// opens on what there is to do: the sections, the sentences to cut, and a card
// for each paragraph that reads as AI. The paper itself, with those paragraphs
// shaded, is the other view, and a click on one opens the same card beside it.
// When the model couldn't tell AI writing from human writing, that is all the
// report says.
import {
  useCallback,
  useContext,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import useContainerWidth from "../../hooks/useContainerWidth";
import { useFindBar } from "../../hooks/useFindBar";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import {
  cardEdits,
  isDecided,
  isOpenCut,
  isRewriting,
  openCuts,
  paperOpenings,
  readingProgress,
  readingSections,
  sectionNote,
  undecidedCards,
  withoutOverlaps,
  workOrder,
  type ReadingCard,
  type ReadingCut,
  type ReadingSection,
} from "../../lib/reading";
import type { DocumentEdit, EditReading, EditSet } from "../../lib/reviewTypes";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import IconButton from "../../ui/IconButton";
import DecisionNotice from "./DecisionNotice";
import SegmentedControl from "../../ui/SegmentedControl";
import { Icon } from "../../ui/icons";
import useFindingNotes from "../report-workspace/useFindingNotes";
import CutList from "./CutList";
import { Repeats, type OpenPassage } from "./EditsReader";
import FindBar from "./FindBar";
import ParagraphCard, {
  isWriting,
  type Choices,
  type LoadSource,
  type NamePassage,
} from "./ParagraphCard";
import {
  ReaderSettingsContext,
  useReaderSettingsState,
} from "./ReaderSettings";
import ReadingContents from "./ReadingContents";
import { handleReadingKey } from "./readingKeys";
import ReadingOverview, { readingTotal } from "./ReadingOverview";
import ReadingSectionCards from "./ReadingSectionCards";
import ShadedPaper, { openerId, type PaperParagraph } from "./ShadedPaper";
import usePangramLabels from "./usePangramLabels";
import "./reviewReader.css";
import "./revisionPriorities.css";
import "./editsReader.css";
import "./readingReader.css";

type View = "edits" | "paper";

const shaded = (number: number) => ({
  className: "is-ai",
  title: "Reads as AI",
  label: `Edit ${number}, reads as AI`,
});

/** A guess at a card's height, so the page keeps its length before the card is
 *  drawn. About 85 characters fit on a line. */
function cardHeight({ paragraph, sentences }: ReadingCard): CSSProperties {
  const lines = Math.ceil(paragraph.text.length / 85);
  return {
    containIntrinsicBlockSize: `auto ${lines * 1.5 + sentences.length * 6 + 9}rem`,
  };
}

function TestFailed({ test }: { test: EditReading["test"] }) {
  return (
    <div className="review-reader h-full min-h-0 overflow-y-auto">
      {test.finished ? (
        <EmptyState
          title="This model can’t tell AI writing from human writing"
          description={`It got ${test.human_wrong + test.ai_missed} of ${test.human + test.ai} test passages wrong. Choose a stronger model and run the review again.`}
        />
      ) : (
        <EmptyState
          title="The reader test didn’t finish"
          description="Resume this review to try it again."
        />
      )}
    </div>
  );
}

/** What was finished, and where to go on. */
function Done({
  what,
  next,
  left,
  onNext,
}: {
  what: string;
  next?: ReadingSection;
  left: number;
  onNext: (section: ReadingSection) => void;
}) {
  return (
    <p role="status" className="reading-done">
      {what} done.{" "}
      {next ? (
        <>
          Next:{" "}
          <button
            type="button"
            className="edit-place"
            onClick={() => onNext(next)}
          >
            {next.name}, {left} {left === 1 ? "paragraph" : "paragraphs"}
          </button>
          .
        </>
      ) : (
        "Every section is done."
      )}
    </p>
  );
}

interface Props {
  set: EditSet;
  runId: string | null;
  onOpen?: OpenPassage;
  notice?: ReactNode;
  /** Finds a paragraph in the project's LaTeX, for the author's own wording. */
  loadSource?: LoadSource;
  /** Opens the paragraph of an edit in the project's LaTeX. */
  onSource?: (edit: DocumentEdit) => void;
  /** The paragraph to return to after checking the project file. */
  initialEditId?: string;
  /** Picks the project that LaTeX is in. */
  latexControl?: ReactNode;
}

export default function ReadingReader(props: Props & { reading: EditReading }) {
  return props.reading.test.passed ? (
    <Reading {...props} />
  ) : (
    <TestFailed test={props.reading.test} />
  );
}

function Reading({
  set,
  reading,
  runId,
  onOpen,
  notice,
  loadSource,
  onSource,
  initialEditId,
  latexControl,
}: Props & { reading: EditReading }) {
  const instance = useId().replace(/[^a-zA-Z0-9_-]/g, "");
  const cardId = useCallback(
    (number: number) => `reading-${instance}-${number}`,
    [instance],
  );
  const cutId = useCallback(
    (edit: string) => `reading-${instance}-cut-${edit}`,
    [instance],
  );
  const passageId = useCallback(
    (segment: number) => `reading-${instance}-passage-${segment}`,
    [instance],
  );
  const headingId = useCallback(
    (index: number) => `reading-${instance}-paper-${index}`,
    [instance],
  );
  const repeatsId = `reading-${instance}-repeats`;
  const contentRef = useRef<HTMLDivElement>(null);
  const viewportRef = useRef<HTMLDivElement>(null);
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
  const compact = readerWidth !== null && readerWidth < 760;

  const notes = useFindingNotes(runId);
  const { setChoice } = notes;
  const sections = useMemo(() => readingSections(set), [set]);
  const ordered = useMemo(
    () => workOrder(sections.filter((section) => section.cards.length > 0)),
    [sections],
  );
  const openings = useMemo(() => paperOpenings(reading.paragraphs), [reading]);
  const sectionOf = useMemo(
    () =>
      new Map(
        ordered.flatMap((section) =>
          section.cards.map((card) => [card.number, section] as const),
        ),
      ),
    [ordered],
  );
  const cards = useMemo(
    () =>
      new Map(
        ordered
          .flatMap((section) => section.cards)
          .map((card) => [card.number, card] as const),
      ),
    [ordered],
  );

  const annotations = useMemo(
    () => withoutOverlaps(cards.values(), notes.annotations),
    [cards, notes.annotations],
  );
  // The reader names other paragraphs by numbers of its own ("P12"). The
  // author knows them by their edit, or by their page. A paper that writes
  // such names itself, as for percentiles, keeps every reason as it is.
  const namePassage = useMemo<NamePassage | undefined>(() => {
    if (reading.paragraphs.some((row) => /\bP\d+\b/.test(row.text)))
      return undefined;
    const edits = new Map(
      [...cards.values()].map((card) => [card.paragraph.number, card.number]),
    );
    const rows = new Map(reading.paragraphs.map((row) => [row.number, row]));
    return (paragraph) => {
      const edit = edits.get(paragraph);
      if (edit !== undefined)
        return { label: `Edit ${edit}`, href: `#${cardId(edit)}` };
      const row = rows.get(paragraph);
      if (!row) return undefined;
      return {
        label: row.page ? `the passage on p. ${row.page}` : "another passage",
      };
    };
  }, [cards, reading, cardId]);

  const [view, setView] = useState<View>("edits");
  // The cuts that were open when their list was, or null while it's closed.
  const [cutting, setCutting] = useState<readonly ReadingCut[] | null>(null);
  const [behindOpen, setBehindOpen] = useState(() =>
    ordered.every((section) => section.behind),
  );
  // The cards whose box for the author's wording was opened or closed.
  const [writing, setWriting] = useState<ReadonlyMap<number, boolean>>(
    new Map(),
  );
  // The card whose box was just asked for. Find can draw the page afresh as the
  // box opens, so the card itself can't remember.
  const asked = useRef<number | null>(null);
  // The card open beside the paper, and the one the keyboard was last at.
  const [chosen, setChosen] = useState<number | null>(null);
  const [beside, setBeside] = useState(false);
  // The card whose decision finished its section.
  const [finished, setFinished] = useState<number | null>(null);
  const [active, setActive] = useState("");

  const progress = readingProgress(ordered, annotations);
  const cuts = useMemo(
    () => openCuts(sections, annotations),
    [sections, annotations],
  );
  const start = ordered.find(
    (section) => undecidedCards(section, annotations).length > 0,
  );

  // Find wraps matches in the page React drew, so content that changes after a
  // search is mounted afresh rather than compared with the marked page.
  const drawn = useMemo(
    () =>
      ordered
        .map((section) =>
          [
            annotations[sectionNote(section)]?.status,
            ...section.cards.map(
              (card) =>
                cardEdits(card)
                  .map(({ id }) => {
                    const { status, version } = annotations[id] ?? {};
                    return `${status ?? ""}${version ?? ""}`;
                  })
                  .join(".") +
                (isWriting(card, annotations, writing.get(card.number))
                  ? "w"
                  : ""),
            ),
          ].join(),
        )
        .join(";"),
    [ordered, annotations, writing],
  );
  const [withPangram, setWithPangram] = useState(false);
  const signature =
    view === "paper"
      ? `paper:${chosen}:${withPangram}`
      : [cutting?.length, behindOpen, finished, drawn].join(":");
  const find = useFindBar(contentRef, signature);
  const [mount, setMount] = useState({
    signature,
    view,
    key: 0,
    mutations: find.mutations,
  });
  let contentKey = mount.key;
  if (mount.signature !== signature) {
    contentKey =
      find.mutations === mount.mutations && view === mount.view
        ? mount.key
        : mount.key + 1;
    setMount({ signature, view, key: contentKey, mutations: find.mutations });
  }
  const findRequest = settings.findRequest;
  const [seenFind, setSeenFind] = useState(findRequest);
  if (findRequest !== seenFind) {
    setSeenFind(findRequest);
    find.setOpen(true);
  }
  // A search looks through the notes and appendices too.
  if (find.query && view === "edits" && !cutting && !behindOpen)
    setBehindOpen(true);

  const choose = useCallback((number: number) => {
    setChosen(number);
    setBeside(true);
  }, []);
  const showPassage = (number: number) =>
    document
      .getElementById(passageId(number))
      ?.scrollIntoView?.({ block: "center" });

  // Where to go once the page shows it.
  const [target, setTarget] = useState<{ id: string } | null>(null);
  const returned = useRef<string | null>(null);
  useEffect(() => {
    // Decisions can change a card's height. Restore the passage after they load.
    if (
      !initialEditId ||
      returned.current === initialEditId ||
      (!notes.loaded && !notes.error)
    )
      return;
    const card = [...cards.values()].find(
      (item) => item.whole?.id === initialEditId,
    );
    if (!card) return;
    returned.current = initialEditId;
    if (sectionOf.get(card.number)?.behind) setBehindOpen(true);
    setTarget({ id: cardId(card.number) });
  }, [initialEditId, notes.loaded, notes.error, cards, sectionOf, cardId]);
  useEffect(() => {
    if (!target) return;
    const go = () => {
      const node = document.getElementById(target.id);
      node?.scrollIntoView?.({ block: "start" });
      return node;
    };
    go()?.focus({ preventScroll: true });
    // Cards above it get their real height once they are near the window.
    const frame = requestAnimationFrame(go);
    return () => cancelAnimationFrame(frame);
  }, [target]);
  const goTo = (id: string) => {
    if (compact) setCompactOpen(false);
    setTarget({ id });
  };
  const goToCard = (card: ReadingCard) => {
    if (view === "paper") {
      choose(card.number);
      showPassage(card.number);
      return;
    }
    setCutting(null);
    if (sectionOf.get(card.number)?.behind) setBehindOpen(true);
    goTo(cardId(card.number));
  };
  const sectionId = (section: ReadingSection) =>
    `reading-${instance}-section-${ordered.indexOf(section)}`;
  const goToSection = (section: ReadingSection) => {
    setActive(sectionNote(section));
    if (view === "paper") {
      goTo(headingId(openings.indexOf(section.name)));
      return;
    }
    setCutting(null);
    if (section.behind) setBehindOpen(true);
    goTo(sectionId(section));
  };
  const goToStart = (section: ReadingSection) => {
    const [first] = undecidedCards(section, annotations);
    if (first) goToCard(first);
  };
  const goToCuts = () => {
    const open = cutting ?? cuts;
    setCutting(open);
    setActive("cuts");
    const first = open.find((cut) => isOpenCut(cut, annotations)) ?? open[0];
    if (first) goTo(cutId(first.edit.id));
  };

  // The page a view was at, for coming back to it.
  const places = useRef<Partial<Record<View, number>>>({});
  const changeView = (next: View) => {
    places.current[view] = viewportRef.current?.scrollTop;
    setView(next);
    setActive("");
  };
  useLayoutEffect(() => {
    if (viewportRef.current)
      viewportRef.current.scrollTop = places.current[view] ?? 0;
  }, [view]);

  // Cards keep these from one decision to the next, so only those that changed
  // are drawn anew.
  const latest = useRef({ annotations, sectionOf });
  latest.current = { annotations, sectionOf };
  const decide = useCallback(
    (card: ReadingCard, choices: Choices) => {
      const { annotations, sectionOf } = latest.current;
      const after = { ...annotations, ...choices };
      for (const [id, choice] of Object.entries(choices)) setChoice(id, choice);
      const section = sectionOf.get(card.number);
      if (!section || isDecided(card, annotations) === isDecided(card, after))
        return;
      const done = undecidedCards(section, after).length === 0;
      setFinished((was) =>
        done && !isRewriting(section, after)
          ? card.number
          : was !== null && sectionOf.get(was) === section
            ? null
            : was,
      );
    },
    [setChoice],
  );
  const setOpened = useCallback((card: ReadingCard, open: boolean) => {
    setWriting((was) => new Map(was).set(card.number, open));
  }, []);

  const pangram = usePangramLabels(runId, reading, view === "paper");
  const paper = useMemo<PaperParagraph[]>(() => {
    const numbers = new Map(
      [...cards.values()].map((card) => [card.paragraph.number, card.number]),
    );
    return reading.paragraphs.map((row) => ({
      chapter: row.chapter,
      section: row.section,
      page: row.page,
      footnote: row.footnote,
      second:
        withPangram && pangram?.get(row.number)
          ? `Pangram: ${pangram.get(row.number)}`
          : undefined,
      pieces: [
        {
          text: row.text,
          segment: row.verdict === "ai" ? numbers.get(row.number) : undefined,
        },
      ],
    }));
  }, [cards, reading, pangram, withPangram]);
  const shadedCards = useMemo(
    () =>
      paper.flatMap(({ pieces }) => {
        const card = cards.get(pieces[0].segment ?? 0);
        return card ? [card] : [];
      }),
    [cards, paper],
  );
  /** J and K in the paper go from one shaded paragraph to the next. */
  const step = (by: 1 | -1) => {
    const at = shadedCards.findIndex((card) => card.number === chosen);
    const next = shadedCards[at < 0 ? 0 : at + by];
    if (!next) return;
    choose(next.number);
    showPassage(next.number);
  };
  const besideCard =
    view === "paper" && beside && chosen !== null
      ? cards.get(chosen)
      : undefined;
  const besideId = `reading-${instance}-beside`;
  // It opens at the keyboard, so Enter and J go on from there.
  const besideNumber = besideCard?.number;
  useEffect(() => {
    if (besideNumber !== undefined)
      document.getElementById(besideId)?.focus({ preventScroll: true });
  }, [besideNumber, besideId]);
  const closeBeside = () => {
    setBeside(false);
    readerRef.current?.focus({ preventScroll: true });
    // Back to its passage, once the paper shows again.
    if (chosen !== null)
      requestAnimationFrame(() =>
        document
          .getElementById(openerId(passageId(chosen)))
          ?.focus({ preventScroll: true }),
      );
  };
  // Beside the text when both fit, otherwise over it.
  const covers = readerWidth !== null && readerWidth < 960;

  const cardProps = (card: ReadingCard) => ({
    card,
    annotations,
    ready: notes.loaded,
    opened: writing.get(card.number),
    onOpened: setOpened,
    asked,
    onDecide: decide,
    onOpen,
    loadSource,
    onSource,
    namePassage,
  });
  const done = (what: string) => (
    <Done
      what={what}
      next={start}
      left={start ? undecidedCards(start, annotations).length : 0}
      onNext={goToStart}
    />
  );
  /** Under the decision that finished a section: what comes next. */
  const finish = (card: ReadingCard) => {
    const section = sectionOf.get(card.number);
    return finished === card.number && section ? done(section.name) : null;
  };

  const edits = (
    <>
      <ReadingOverview
        reading={reading}
        sections={sections}
        decisions={annotations}
        cuts={cuts.length}
        start={start}
        onSection={(section) =>
          isRewriting(section, annotations)
            ? goToSection(section)
            : goToCard(section.cards[0])
        }
        onCuts={goToCuts}
        onStart={goToStart}
      />
      {cutting ? (
        <section aria-label="Cuts" className="reading-section">
          <div className="reading-heading">
            <h2>Cuts</h2>
            <Button
              size="sm"
              variant="quiet"
              onClick={() => {
                setCutting(null);
                readerRef.current?.focus({ preventScroll: true });
              }}
            >
              Close
            </Button>
          </div>
          <CutList
            cuts={cutting}
            annotations={annotations}
            ready={notes.loaded}
            cutId={cutId}
            onDecide={decide}
            onOpen={onOpen}
          />
          {!cuts.length && done("Cuts")}
        </section>
      ) : (
        ordered.map((section) => (
          <ReadingSectionCards
            key={section.name}
            section={section}
            headingId={sectionId(section)}
            annotations={annotations}
            ready={notes.loaded}
            open={!section.behind || behindOpen}
            onToggle={
              section.behind ? () => setBehindOpen(!behindOpen) : undefined
            }
            onRewrite={(rewriting) =>
              setChoice(sectionNote(section), {
                status: rewriting ? "done" : "",
              })
            }
            onOpen={onOpen}
          >
            {section.cards.map((card) => (
              <div
                key={card.number}
                className="reading-slot"
                style={cardHeight(card)}
              >
                <ParagraphCard {...cardProps(card)} id={cardId(card.number)} />
                {finish(card)}
              </div>
            ))}
          </ReadingSectionCards>
        ))
      )}
      {!cutting && (
        <Repeats
          id={repeatsId}
          set={set}
          onOpen={onOpen}
          linkTo={(id) => {
            const card = [...cards.values()].find((item) =>
              cardEdits(item).some((edit) => edit.id === id),
            );
            return (
              card && {
                number: card.number,
                href: `#${cardId(card.number)}`,
              }
            );
          }}
        />
      )}
    </>
  );

  const text = {
    fontSize: `${(16 * settings.fontScale) / 100}px`,
    "--edit-passage-font": settings.serifReading
      ? '"Source Serif 4", Georgia, serif'
      : "var(--ui-font-sans)",
    "--report-unit": `${settings.fontScale / 100}px`,
    lineHeight: settings.relaxedLeading ? 1.7 : 1.5,
    maxWidth: settings.wideReading ? "calc(84ch + 6rem)" : "calc(68ch + 6rem)",
  } as CSSProperties;

  return (
    <div
      ref={readerRef}
      tabIndex={-1}
      className={`report-reader review-reader reading-reader relative flex h-full min-h-0 min-w-0 ${compact ? "reader-compact flex-col" : ""}`}
      onKeyDown={(event) =>
        handleReadingKey(event, view === "paper" ? step : undefined)
      }
      onClickCapture={(event) => {
        const href =
          event.target instanceof Element
            ? event.target.closest("a[href^='#']")?.getAttribute("href")
            : null;
        if (!href) return;
        // Never let a fragment navigate the app's own router.
        event.preventDefault();
        const card = [...cards.values()].find(
          ({ number }) => href === `#${cardId(number)}`,
        );
        if (card) goToCard(card);
      }}
    >
      <FindBar find={find} />
      <ReadingContents
        sections={
          view === "paper"
            ? sections.filter((section) => openings.includes(section.name))
            : ordered
        }
        decisions={annotations}
        progress={progress}
        cuts={view === "edits" && (cuts.length || cutting) ? cuts.length : null}
        repeats={view === "edits" && !cutting && !!set.repeats?.length}
        active={active || (cutting ? "cuts" : "")}
        compact={compact}
        open={compact ? compactOpen : contentsOpen}
        setOpen={compact ? setCompactOpen : setContentsOpen}
        width={contentsWidth}
        setWidth={setContentsWidth}
        onSection={goToSection}
        onCuts={goToCuts}
        onRepeats={() => {
          setActive("repeats");
          goTo(repeatsId);
        }}
      />
      <div className="flex min-h-0 min-w-0 flex-1 flex-col">
        <div
          className="reading-bar"
          data-contents={compact || contentsOpen || undefined}
        >
          <strong>{readingTotal(reading)}</strong>
          {latexControl && <span className="mr-auto">{latexControl}</span>}
          {view === "paper" && pangram && (
            <Button
              size="sm"
              variant="quiet"
              className="reading-pangram"
              aria-pressed={withPangram}
              onClick={() => setWithPangram(!withPangram)}
            >
              Pangram labels
            </Button>
          )}
          <SegmentedControl
            label="View"
            value={view}
            options={[
              { value: "edits", label: "Edits" },
              { value: "paper", label: "Paper" },
            ]}
            onChange={changeView}
          />
        </div>
        <div className="flex min-h-0 min-w-0 flex-1">
          <div
            ref={viewportRef}
            hidden={covers && !!besideCard}
            className="min-h-0 min-w-0 flex-1 overflow-y-auto"
            onScroll={(event) => {
              // Only the few headings are measured, never the cards.
              const viewport = event.currentTarget;
              const top =
                viewport.getBoundingClientRect().top +
                Math.min(96, viewport.clientHeight / 4);
              const headings = viewport.querySelectorAll<HTMLElement>(
                view === "paper" ? ".paper-chapter" : "[data-reading-section]",
              );
              let at = -1;
              headings.forEach((node, index) => {
                if (node.getBoundingClientRect().top <= top) at = index;
              });
              if (at < 0) setActive("");
              else
                setActive(
                  sectionNote(
                    view === "paper" ? { name: openings[at] } : ordered[at],
                  ),
                );
            }}
          >
            <div
              key={contentKey}
              ref={contentRef}
              className={`report-content ${view === "paper" ? "paper-text" : ""}`}
              style={text}
            >
              {notice}
              <DecisionNotice notes={notes} />
              {view === "paper" ? (
                <ShadedPaper
                  paragraphs={paper}
                  mark={shaded}
                  current={beside ? chosen : null}
                  passageId={passageId}
                  sectionId={headingId}
                  onPassage={choose}
                  onOpen={onOpen}
                />
              ) : (
                edits
              )}
            </div>
          </div>
          {besideCard && (
            <aside
              aria-label={`Edit ${besideCard.number}`}
              className="reading-beside"
              onKeyDown={(event) => {
                if (event.key !== "Escape" || event.defaultPrevented) return;
                event.preventDefault();
                closeBeside();
              }}
            >
              <div className="reading-close">
                <IconButton size="sm" label="Close" onClick={closeBeside}>
                  <Icon name="close" className="h-4 w-4" />
                </IconButton>
              </div>
              <div className="report-content" style={text}>
                <ParagraphCard
                  key={besideCard.number}
                  {...cardProps(besideCard)}
                  id={besideId}
                />
                {finish(besideCard)}
              </div>
            </aside>
          )}
        </div>
      </div>
    </div>
  );
}
