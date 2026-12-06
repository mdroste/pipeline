import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type RefObject,
} from "react";
import PageHeader from "../../ui/PageHeader";
import { Icon, type IconName } from "../../ui/icons";
import { router } from "../../lib/router";
import { openGetStarted, type GetStartedView } from "../../lib/getStarted";
import type { ProfileSummary } from "../../lib/workflowTypes";
import type { AppPage } from "../NavRail";
import { HelpContext, Keys, MOD, type HelpActions } from "./parts";
import { BUILTIN_REVIEWS, GUIDE, REFERENCE, type HelpTopic } from "./topics";
import "./HelpPage.css";

const START = "start";
/** Every topic, in page order. */
const ORDER = [START, ...GUIDE.map((t) => t.id), ...REFERENCE.map((t) => t.id)];
const REFERENCE_IDS = new Set(REFERENCE.map((topic) => topic.id));
const domId = (id: string) => `help-${id}`;
const SEARCH_HIGHLIGHT = "help-search";
const findTopic = (root: HTMLElement | null, id: string) =>
  root?.querySelector<HTMLElement>(`[data-help-topic="${id}"]`);

/** The same tints Home gives its starting points. */
const TONES: Record<string, string> = {
  review:
    "bg-violet-50 text-violet-700 dark:bg-violet-400/15 dark:text-violet-300",
  report:
    "bg-violet-50 text-violet-700 dark:bg-violet-400/15 dark:text-violet-300",
  projects: "bg-blue-50 text-blue-700 dark:bg-blue-400/15 dark:text-blue-300",
  automations:
    "bg-success-soft text-success dark:bg-neutral-400/15 dark:text-neutral-300",
  "project-example":
    "bg-blue-50 text-blue-700 dark:bg-blue-400/15 dark:text-blue-300",
  example:
    "bg-violet-50 text-violet-700 dark:bg-violet-400/15 dark:text-violet-300",
};

const TOURS: {
  view: GetStartedView;
  title: string;
  hint: string;
  icon: IconName;
}[] = [
  {
    view: "setup",
    title: "Set up Pipeline",
    hint: "Connect a model and find the research tools on this computer.",
    icon: "settings",
  },
  {
    view: "example",
    title: "See an example review",
    hint: "Follow a review of an invented paper from setup to its findings.",
    icon: "review",
  },
  {
    view: "project-example",
    title: "Explore an example project",
    hint: "Create a sample project, then try its notes, action items, and review.",
    icon: "project",
  },
];

const PLACES: { page: AppPage; name: string; hint: string; icon: IconName }[] =
  [
    {
      page: "home",
      name: "Home",
      hint: "Start something new or pick up recent work.",
      icon: "home",
    },
    {
      page: "project-index",
      name: "Projects",
      hint: "Each paper with its documents, files, notes, and conversations.",
      icon: "project",
    },
    {
      page: "history",
      name: "Reviews",
      hint: "New reviews, past reports, and the review designer.",
      icon: "review",
    },
    {
      page: "tasks",
      name: "Automations",
      hint: "Work that runs now, later, or on a schedule.",
      icon: "tasks",
    },
    {
      page: "activity",
      name: "Activity",
      hint: "Reviews, conversations, and automations that are running.",
      icon: "activity",
    },
    {
      page: "settings",
      name: "Settings",
      hint: "Models, appearance, storage, and notifications.",
      icon: "settings",
    },
  ];

function normalize(text: string) {
  return text
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/[‘’]/g, "'")
    .toLowerCase();
}

const reducedMotion = () =>
  window.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;

interface Props {
  onNavigate?: (page: AppPage) => void;
  onOpenPdfSettings?: () => void;
  initialSection?: "privacy";
  builtinProfiles: ProfileSummary[];
  /** Beside the search field, such as a Back button. */
  headerAction?: ReactNode;
  footer?: ReactNode;
}

export default function HelpContent({
  onNavigate,
  onOpenPdfSettings,
  initialSection,
  builtinProfiles,
  headerAction,
  footer,
}: Props) {
  const rootRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  /** A topic chosen from the contents stays current until the reader scrolls. */
  const pinned = useRef<string | null>(null);
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<Set<string> | null>(null);
  const [openRefs, setOpenRefs] = useState<Set<string>>(
    () => new Set(initialSection ? [initialSection] : []),
  );
  const [active, setActive] = useState<string>(initialSection ?? START);

  const showTopic = useCallback((id: string, smooth = true) => {
    if (REFERENCE_IDS.has(id))
      setOpenRefs((open) => (open.has(id) ? open : new Set(open).add(id)));
    pinned.current = id;
    setActive(id);
    // Wait a frame so a reference topic has opened before it scrolls.
    requestAnimationFrame(() => {
      const element = findTopic(rootRef.current, id);
      element?.scrollIntoView?.({
        block: "start",
        behavior: smooth && !reducedMotion() ? "smooth" : "auto",
      });
      element
        ?.querySelector<HTMLElement>("[data-help-focus]")
        ?.focus({ preventScroll: true });
    });
  }, []);

  useEffect(() => {
    if (initialSection) showTopic(initialSection, false);
  }, [initialSection, showTopic]);

  // Filter topics by their visible text, and open reference topics that match.
  useEffect(() => {
    const terms = normalize(query).split(/\s+/).filter(Boolean);
    if (!terms.length) {
      setMatches(null);
      return;
    }
    const found = new Set(
      ORDER.filter((id) => {
        const text = normalize(
          findTopic(rootRef.current, id)?.textContent ?? "",
        );
        return terms.every((term) => text.includes(term));
      }),
    );
    setMatches(found);
    const refs = [...found].filter((id) => REFERENCE_IDS.has(id));
    if (refs.length) setOpenRefs((open) => new Set([...open, ...refs]));
  }, [query, builtinProfiles]);

  // Mark the matched words where the browser supports custom highlights.
  useEffect(() => {
    if (typeof Highlight === "undefined" || !("highlights" in CSS)) return;
    const registry = CSS.highlights;
    const terms = query.toLowerCase().split(/\s+/).filter(Boolean);
    if (!matches || !terms.length) return;
    const ranges: Range[] = [];
    for (const id of matches) {
      const element = findTopic(rootRef.current, id);
      if (!element) continue;
      const walker = document.createTreeWalker(element, NodeFilter.SHOW_TEXT);
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const text = node.textContent?.toLowerCase() ?? "";
        for (const term of terms) {
          for (
            let at = text.indexOf(term);
            at !== -1 && ranges.length < 500;
            at = text.indexOf(term, at + term.length)
          ) {
            const range = document.createRange();
            range.setStart(node, at);
            range.setEnd(node, at + term.length);
            ranges.push(range);
          }
        }
      }
    }
    registry.set(SEARCH_HIGHLIGHT, new Highlight(...ranges));
    return () => {
      registry.delete(SEARCH_HIGHLIGHT);
    };
  }, [matches, query]);

  // The current topic is the last one whose top has passed the top of the view.
  useEffect(() => {
    const root = rootRef.current;
    if (!root) return;
    let frame = 0;
    const update = (scroller: Element) => {
      if (pinned.current) return;
      const line = scroller.getBoundingClientRect().top + 120;
      let current = START;
      for (const id of ORDER) {
        const element = findTopic(root, id);
        if (!element || element.hidden) continue;
        if (element.getBoundingClientRect().top > line) break;
        current = id;
      }
      setActive(current);
    };
    const onScroll = (event: Event) => {
      const scroller = event.target;
      if (!(scroller instanceof Element) || !scroller.contains(root)) return;
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => update(scroller));
    };
    const release = () => {
      pinned.current = null;
    };
    document.addEventListener("scroll", onScroll, {
      capture: true,
      passive: true,
    });
    document.addEventListener("wheel", release, { passive: true });
    document.addEventListener("touchmove", release, { passive: true });
    document.addEventListener("keydown", release);
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("scroll", onScroll, { capture: true });
      document.removeEventListener("wheel", release);
      document.removeEventListener("touchmove", release);
      document.removeEventListener("keydown", release);
    };
  }, []);

  // "/" moves to the search field, as on most documentation sites.
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "/" || event.metaKey || event.ctrlKey || event.altKey)
        return;
      const target = event.target as HTMLElement | null;
      if (
        target?.closest?.(
          "input, textarea, select, [contenteditable='true']",
        ) ||
        document.querySelector("[aria-modal='true']")
      )
        return;
      event.preventDefault();
      searchRef.current?.focus();
    };
    document.addEventListener("keydown", onKeyDown);
    return () => document.removeEventListener("keydown", onKeyDown);
  }, []);

  // The installed designs, in their installed names, each with its description.
  // Until the list arrives, or if none match, every described design shows.
  const builtinReviews = useMemo(() => {
    const installed = builtinProfiles.flatMap((profile) => {
      const known = BUILTIN_REVIEWS.find((review) => review.id === profile.id);
      return known
        ? [{ name: profile.name, description: known.description }]
        : [];
    });
    return installed.length > 0 ? installed : BUILTIN_REVIEWS;
  }, [builtinProfiles]);

  const actions = useMemo<HelpActions>(
    () => ({
      go: onNavigate,
      goSettings:
        onNavigate &&
        ((section, targetId) =>
          void router.navigate({ page: "settings", section, targetId })),
      openPdfSettings: onOpenPdfSettings,
      startTour: openGetStarted,
      showTopic,
      builtinReviews,
    }),
    [onNavigate, onOpenPdfSettings, showTopic, builtinReviews],
  );

  const shown = (id: string) => !matches || matches.has(id);
  const guideShown = GUIDE.filter((topic) => shown(topic.id));
  const referenceShown = REFERENCE.filter((topic) => shown(topic.id));
  const trimmed = query.trim();

  return (
    <HelpContext.Provider value={actions}>
      <div ref={rootRef} className="help-column">
        <PageHeader
          title="Help"
          action={
            <div className="help-header-actions">
              <SearchField
                inputRef={searchRef}
                value={query}
                onChange={setQuery}
              />
              {headerAction}
            </div>
          }
        />
        <div className="help-layout">
          <div className="help-main">
            {matches && (
              <p className="help-results" role="status">
                {matches.size === 0
                  ? `Nothing in Help matches “${trimmed}”.`
                  : `${matches.size} ${matches.size === 1 ? "topic matches" : "topics match"} “${trimmed}”.`}{" "}
                <button
                  type="button"
                  className="help-results-clear"
                  onClick={() => {
                    setQuery("");
                    searchRef.current?.focus();
                  }}
                >
                  Show all topics
                </button>
              </p>
            )}

            <section
              id={domId(START)}
              data-help-topic={START}
              aria-labelledby="help-start-title"
              className="help-start"
              hidden={!shown(START)}
            >
              <p className="help-lede">
                Pipeline reviews your drafts, helps you work on papers and code
                with an AI assistant, and automates work you repeat.
              </p>
              <div className="help-label-row">
                <h2
                  id="help-start-title"
                  tabIndex={-1}
                  data-help-focus
                  className="help-label"
                >
                  Start here
                </h2>
                <p className="help-label-note">
                  The examples need no model connection.
                </p>
              </div>
              <div className="help-tours">
                {TOURS.map((tour) => (
                  <button
                    key={tour.view}
                    type="button"
                    className="help-tour"
                    onClick={() => actions.startTour(tour.view)}
                  >
                    <span
                      className={`help-well help-well--lg ${TONES[tour.view] ?? ""}`}
                    >
                      <Icon name={tour.icon} className="help-well-icon" />
                    </span>
                    <span className="help-tour-title">{tour.title}</span>
                    <span className="help-tour-hint">{tour.hint}</span>
                    <span className="help-tour-go" aria-hidden="true">
                      Start
                      <Icon name="arrow" className="help-go-arrow" />
                    </span>
                  </button>
                ))}
              </div>

              <div className="help-label-row">
                <h2 className="help-label">Find your way around</h2>
                <p className="help-label-note">
                  Press <Keys keys={[MOD, "K"]} /> to search everything.
                </p>
              </div>
              <ul className="help-map">
                {PLACES.map((place) => {
                  const inner = (
                    <>
                      <span className="help-well">
                        <Icon name={place.icon} className="help-well-icon" />
                      </span>
                      <span className="help-map-text">
                        <span className="help-map-name">{place.name}</span>
                        <span className="help-map-hint">{place.hint}</span>
                      </span>
                    </>
                  );
                  return (
                    <li key={place.name}>
                      {onNavigate ? (
                        <button
                          type="button"
                          className="help-map-item"
                          aria-label={`Go to ${place.name}`}
                          onClick={() => onNavigate(place.page)}
                        >
                          {inner}
                        </button>
                      ) : (
                        <div className="help-map-item">{inner}</div>
                      )}
                    </li>
                  );
                })}
              </ul>
            </section>

            {/* Groups stay mounted while hidden: search reads their text. */}
            <div className="help-group" hidden={guideShown.length === 0}>
              <div className="help-label-row">
                <h2 className="help-label">Guide</h2>
                {!matches && (
                  <p className="help-label-note">
                    Six steps from setup to automation.
                  </p>
                )}
              </div>
              {GUIDE.map((topic, index) => (
                <Chapter
                  key={topic.id}
                  topic={topic}
                  step={index + 1}
                  hidden={!shown(topic.id)}
                  next={matches ? undefined : GUIDE[index + 1]}
                  onNext={showTopic}
                />
              ))}
            </div>

            <div className="help-group" hidden={referenceShown.length === 0}>
              <div className="help-label-row">
                <h2 className="help-label">Reference</h2>
              </div>
              <div className="help-ref">
                {REFERENCE.map((topic) => (
                  <ReferenceTopic
                    key={topic.id}
                    topic={topic}
                    hidden={!shown(topic.id)}
                    open={openRefs.has(topic.id)}
                    onOpenChange={(isOpen) =>
                      setOpenRefs((open) => {
                        if (open.has(topic.id) === isOpen) return open;
                        const next = new Set(open);
                        if (isOpen) next.add(topic.id);
                        else next.delete(topic.id);
                        return next;
                      })
                    }
                  />
                ))}
              </div>
            </div>
            {footer}
          </div>

          <aside className="help-aside">
            <Contents active={active} shown={shown} onSelect={showTopic} />
          </aside>
        </div>
      </div>
    </HelpContext.Provider>
  );
}

function SearchField({
  inputRef,
  value,
  onChange,
}: {
  inputRef: RefObject<HTMLInputElement | null>;
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <div className="help-search">
      <Icon name="search" className="help-search-icon" />
      <input
        ref={inputRef}
        type="search"
        aria-label="Search Help"
        placeholder="Search Help"
        value={value}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={(event) => {
          if (event.key === "Escape" && value) {
            event.preventDefault();
            onChange("");
          }
        }}
      />
      {value ? (
        <button
          type="button"
          className="help-search-clear"
          aria-label="Clear search"
          onClick={() => {
            onChange("");
            inputRef.current?.focus();
          }}
        >
          <Icon name="close" className="h-3.5 w-3.5" />
        </button>
      ) : (
        <kbd className="help-kbd help-search-key" aria-hidden="true">
          /
        </kbd>
      )}
    </div>
  );
}

function Chapter({
  topic,
  step,
  hidden,
  next,
  onNext,
}: {
  topic: HelpTopic;
  step: number;
  hidden: boolean;
  next?: HelpTopic;
  onNext: (id: string) => void;
}) {
  const { Body } = topic;
  const titleId = `${domId(topic.id)}-title`;
  return (
    <section
      id={domId(topic.id)}
      data-help-topic={topic.id}
      aria-labelledby={titleId}
      className="help-chapter"
      hidden={hidden}
    >
      <header className="help-chapter-head">
        <span className={`help-well help-well--lg ${TONES[topic.id] ?? ""}`}>
          <Icon name={topic.icon} className="help-well-icon" />
        </span>
        <div className="min-w-0">
          <p className="help-chapter-step">Step {step}</p>
          <h3
            id={titleId}
            tabIndex={-1}
            data-help-focus
            className="help-chapter-title"
          >
            {topic.title}
          </h3>
          <p className="help-chapter-lede">{topic.summary}</p>
        </div>
      </header>
      <div className="help-body">
        <Body />
      </div>
      {next && (
        <div className="help-next">
          <button type="button" onClick={() => onNext(next.id)}>
            <span className="help-next-label">Next</span>
            <span className="help-next-title">
              {next.title}
              <Icon name="arrow" className="help-go-arrow" />
            </span>
          </button>
        </div>
      )}
    </section>
  );
}

function ReferenceTopic({
  topic,
  hidden,
  open,
  onOpenChange,
}: {
  topic: HelpTopic;
  hidden: boolean;
  open: boolean;
  onOpenChange: (open: boolean) => void;
}) {
  const { Body } = topic;
  return (
    <details
      id={domId(topic.id)}
      data-help-topic={topic.id}
      className="help-ref-item"
      hidden={hidden}
      open={open}
      onToggle={(event) => onOpenChange(event.currentTarget.open)}
    >
      <summary data-help-focus>
        <span className="help-well">
          <Icon name={topic.icon} className="help-well-icon" />
        </span>
        <span className="help-ref-text">
          <span role="heading" aria-level={3} className="help-ref-title">
            {topic.title}
          </span>
          <span className="help-ref-hint">{topic.summary}</span>
        </span>
        <Icon name="chevron-right" className="help-ref-chevron" />
      </summary>
      <div className="help-body help-ref-body">
        <Body />
      </div>
    </details>
  );
}

function Contents({
  active,
  shown,
  onSelect,
}: {
  active: string;
  shown: (id: string) => boolean;
  onSelect: (id: string) => void;
}) {
  const link = (id: string, label: string, marker?: ReactNode) =>
    shown(id) && (
      <li key={id}>
        <button
          type="button"
          className="help-toc-link"
          aria-current={active === id ? "location" : undefined}
          onClick={() => onSelect(id)}
        >
          {marker}
          <span className="min-w-0">{label}</span>
        </button>
      </li>
    );
  return (
    <nav aria-label="Help topics" className="help-toc">
      <ul>{link(START, "Start here")}</ul>
      {GUIDE.some((topic) => shown(topic.id)) && (
        <>
          <p className="help-toc-label">Guide</p>
          <ol>
            {GUIDE.map((topic, index) =>
              link(
                topic.id,
                topic.title,
                <span className="help-toc-no" aria-hidden="true">
                  {index + 1}
                </span>,
              ),
            )}
          </ol>
        </>
      )}
      {REFERENCE.some((topic) => shown(topic.id)) && (
        <>
          <p className="help-toc-label">Reference</p>
          <ul>{REFERENCE.map((topic) => link(topic.id, topic.title))}</ul>
        </>
      )}
    </nav>
  );
}
