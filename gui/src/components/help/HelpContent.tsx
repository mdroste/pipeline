// The Help page: topics and search on the left, one topic on the right, laid
// out like Settings.
import {
  Fragment,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from "react";
import usePersistentPanelWidth from "../../hooks/usePersistentPanelWidth";
import { openGetStarted } from "../../lib/getStarted";
import { router, type HelpSection } from "../../lib/router";
import type { ProfileSummary } from "../../lib/workflowTypes";
import { Icon } from "../../ui/icons";
import PageHeader from "../../ui/PageHeader";
import type { AppPage } from "../NavRail";
import ResizeHandle from "../ResizeHandle";
import { HelpContext, type HelpActions } from "./parts";
import { BUILTIN_REVIEWS, TOPIC_GROUPS, TOPICS } from "./topics";
import "./HelpPage.css";

const SEARCH_HIGHLIGHT = "help-search";

function normalize(text: string) {
  return text
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "")
    .replace(/[‘’]/g, "'")
    .toLowerCase();
}

const searchTerms = (query: string) =>
  normalize(query).split(/\s+/).filter(Boolean);

/** Every place in `root` that contains one of the terms. */
function termRanges(root: Node, terms: string[]): Range[] {
  const ranges: Range[] = [];
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const text = node.textContent ?? "";
    const plain = normalize(text);
    // An accent that normalizes away would shift every later position.
    if (plain.length !== text.length) continue;
    for (const term of terms)
      for (
        let at = plain.indexOf(term);
        at !== -1;
        at = plain.indexOf(term, at + term.length)
      ) {
        const range = document.createRange();
        range.setStart(node, at);
        range.setEnd(node, at + term.length);
        ranges.push(range);
      }
  }
  return ranges;
}

interface Props {
  onNavigate?: (page: AppPage) => void;
  onOpenPdfSettings?: () => void;
  initialSection?: HelpSection;
  builtinProfiles: ProfileSummary[];
  /** Below the topics, such as the version. */
  footer?: ReactNode;
}

export default function HelpContent({
  onNavigate,
  onOpenPdfSettings,
  initialSection,
  builtinProfiles,
  footer,
}: Props) {
  const paneRef = useRef<HTMLDivElement>(null);
  const titleRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);
  const [selected, setSelected] = useState<HelpSection>(
    initialSection ?? TOPICS[0].id,
  );
  const [query, setQuery] = useState("");
  const [matches, setMatches] = useState<HelpSection[] | null>(null);
  const [navWidth, setNavWidth] = usePersistentPanelWidth(
    "pipeline.ui.helpNavWidth",
    224,
    192,
    320,
  );

  // A search shows its best match, and clearing it returns to the topic that
  // was open.
  const shown = !matches
    ? selected
    : matches.includes(selected)
      ? selected
      : matches[0];
  const topic = TOPICS.find((item) => item.id === shown);

  const select = useCallback((id: HelpSection) => {
    setSelected(id);
    // Back from a page that a topic links to returns to that topic.
    router.remember({ page: "help", section: id });
  }, []);

  /** A link inside a topic goes away with it, so focus moves to the title. */
  const showTopic = useCallback(
    (id: HelpSection) => {
      select(id);
      setQuery("");
      requestAnimationFrame(() => {
        const title = titleRef.current?.querySelector("h1");
        if (!title) return;
        title.tabIndex = -1;
        title.focus({ preventScroll: true });
      });
    },
    [select],
  );

  // A shortcut or Back can ask for a topic while Help is already open.
  useEffect(
    () =>
      router.subscribe(({ route }) => {
        if (route.page !== "help") return;
        setSelected(route.section ?? TOPICS[0].id);
        setQuery("");
      }),
    [],
  );

  // Topics stay mounted while hidden, so search reads the words they show.
  // Topics named by the search come before those that only mention it.
  useLayoutEffect(() => {
    const terms = searchTerms(query);
    if (!terms.length) {
      setMatches(null);
      return;
    }
    const matching = (text: string) => {
      const plain = normalize(text);
      return terms.every((term) => plain.includes(term));
    };
    const found = TOPICS.filter(({ id, title }) =>
      matching(
        `${title} ${paneRef.current?.querySelector(`[data-help-topic="${id}"]`)?.textContent ?? ""}`,
      ),
    );
    setMatches(
      [
        ...found.filter(({ title }) => matching(title)),
        ...found.filter(({ title }) => !matching(title)),
      ].map(({ id }) => id),
    );
  }, [query, builtinProfiles]);

  // Mark the matched words where the browser supports custom highlights.
  useEffect(() => {
    if (typeof Highlight === "undefined" || !("highlights" in CSS)) return;
    const body = paneRef.current?.querySelector(`[data-help-topic="${shown}"]`);
    if (!matches || !body) return;
    const registry = CSS.highlights;
    registry.set(
      SEARCH_HIGHLIGHT,
      new Highlight(...termRanges(body, searchTerms(query))),
    );
    return () => {
      registry.delete(SEARCH_HIGHLIGHT);
    };
  }, [matches, query, shown]);

  useLayoutEffect(() => {
    if (paneRef.current) paneRef.current.scrollTop = 0;
  }, [shown]);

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

  // The installed workflows, in their installed names, each with its description.
  // Until the list arrives, or if none match, every described workflow shows.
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

  const listed = TOPIC_GROUPS.map((group) =>
    group.filter(({ id }) => !matches || matches.includes(id)),
  ).filter((group) => group.length > 0);

  return (
    <HelpContext.Provider value={actions}>
      <div
        className="help-sidebar"
        style={{ "--help-nav-width": `${navWidth}px` } as CSSProperties}
      >
        <h2 className="help-sidebar-title">Help</h2>
        <div className="help-search">
          <Icon name="search" className="help-search-icon" />
          <input
            ref={searchRef}
            className="ui-input"
            type="search"
            aria-label="Search Help"
            aria-keyshortcuts="/"
            placeholder="Search Help…"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Escape") setQuery("");
            }}
          />
        </div>
        <nav aria-label="Help topics">
          {listed.map((group, index) => (
            <Fragment key={group[0].id}>
              {index > 0 && <div className="help-nav-gap" />}
              {group.map(({ id, title }) => (
                <button
                  key={id}
                  type="button"
                  className="help-nav-item"
                  aria-current={shown === id ? "page" : undefined}
                  onClick={() => select(id)}
                >
                  {title}
                </button>
              ))}
            </Fragment>
          ))}
        </nav>
        {footer}
        <ResizeHandle
          currentWidth={navWidth}
          defaultWidth={224}
          label="Resize Help topics"
          min={192}
          max={320}
          onResize={setNavWidth}
        />
      </div>
      <div ref={paneRef} className="help-pane">
        <article className="help-article">
          <div ref={titleRef}>
            <PageHeader
              title={topic?.title ?? `No matches for “${query.trim()}”`}
            />
          </div>
          {TOPICS.map(({ id, Body }) => (
            <div
              key={id}
              data-help-topic={id}
              className="help-body"
              hidden={id !== shown}
            >
              <Body />
            </div>
          ))}
        </article>
      </div>
      <p role="status" className="sr-only">
        {matches &&
          `${matches.length} ${matches.length === 1 ? "topic" : "topics"} found.`}
      </p>
    </HelpContext.Provider>
  );
}
