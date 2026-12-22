import { Icon } from "../../ui/icons";
import IconButton from "../../ui/IconButton";
import SegmentedControl from "../../ui/SegmentedControl";
import Tooltip from "../../ui/Tooltip";
import { type Dispatch, type RefObject, type SetStateAction } from "react";
import type { ReaderFinding } from "./ReviewReader";
import ResizeHandle from "../ResizeHandle";
import type { ReportNavigationEntry } from "../../lib/reportNavigation";
import { copyText } from "../../lib/clipboard";
import { ContextMenu, MenuItem, useContextMenu } from "../../ui";
import SeverityLabel from "./SeverityLabel";
import type { ReportParts } from "./PagedReport";

// The reader's contents: headings and findings, in report order or by topic.
// For a long report shown in parts, each other part is a collapsed group
// whose entries open that part.
interface Props {
  index: Map<string, ReaderFinding>;
  parts?: ReportParts;
  topicOrder: [boolean, Dispatch<SetStateAction<boolean>>];
  compact: boolean;
  contents: ReportNavigationEntry[];
  contentsToggle: RefObject<HTMLButtonElement | null>;
  outlineVisible: boolean;
  outlineId: string;
  setCompactContentsOpen: Dispatch<SetStateAction<boolean>>;
  contentsWidth: number;
  hideContents: () => void;
  anchorPrefix: string;
  activeAnchor: string | null;
  setContentsWidth: (width: number) => void;
  contentsOpen: boolean;
  setContentsOpen: Dispatch<SetStateAction<boolean>>;
  /** The list's heading, when it holds something other than sections. */
  heading?: string;
  /** A short count beside the heading. */
  summary?: string;
  /** What the researcher decided about an entry, by its id. */
  decided?: ReadonlyMap<string, "accept" | "reject">;
}
export default function ReportContents({
  index,
  parts,
  topicOrder,
  compact,
  contents,
  contentsToggle,
  outlineVisible,
  outlineId,
  setCompactContentsOpen,
  contentsWidth,
  hideContents,
  anchorPrefix,
  activeAnchor,
  setContentsWidth,
  contentsOpen,
  setContentsOpen,
  heading = "Contents",
  summary,
  decided,
}: Props) {
  const entryMenu = useContextMenu<ReportNavigationEntry>();
  const menuEntry = entryMenu.target;
  const [byTopic, setByTopic] = topicOrder;
  const topics = new Map<string, ReportNavigationEntry[]>();
  const entries = contents.filter((entry) => entry.kind === "issue");
  if (entries.every((entry) => index.get(anchorPrefix + entry.id)?.topic))
    for (const entry of entries) {
      const topic = index.get(anchorPrefix + entry.id)!.topic!;
      if (!topics.has(topic)) topics.set(topic, []);
      topics.get(topic)!.push(entry);
    }
  // One group per finding would say nothing the list does not.
  const canGroup = topics.size > 0 && topics.size < entries.length;
  function link(entry: ReportNavigationEntry) {
    const finding = index.get(anchorPrefix + entry.id);
    const label = finding?.shortTitle;
    const decision = decided?.get(entry.id);
    return (
      <li key={entry.id}>
        <a
          href={`#${anchorPrefix}${entry.id}`}
          title={label ? entry.text : undefined}
          onContextMenu={entryMenu.onContextMenu(entry)}
          onKeyDown={(event) => entryMenu.onMenuKey(entry, event)}
          aria-current={
            activeAnchor === anchorPrefix + entry.id ? "location" : undefined
          }
          className={`toc-link ${
            entry.kind === "issue"
              ? "toc-issue"
              : entry.level === 1
                ? "toc-h1"
                : "toc-h2"
          } ${decision === "reject" ? "opacity-60" : ""}`}
        >
          {entry.kind === "issue" && (
            <span className="toc-issue-number">#{entry.number}</span>
          )}
          <span>
            {label || entry.text}
            {finding && (
              <SeverityLabel
                severity={finding.issue.severity}
                className="toc-issue-severity"
              />
            )}
            {decision === "accept" && (
              <Icon
                name="check"
                className="ml-1.5 inline h-3.5 w-3.5 text-success"
              />
            )}
            {decision && (
              <span className="sr-only">
                {decision === "accept" ? ", accepted" : ", skipped"}
              </span>
            )}
          </span>
        </a>
      </li>
    );
  }
  const shown = contents.length > 0 || !!parts;
  const currentList =
    canGroup && byTopic ? (
      <>
        {Array.from(topics, ([topic, items]) => (
          <details className="reader-group" key={topic} open>
            <summary>
              <span>{topic}</span>
              <span>{items.length}</span>
            </summary>
            <ul>{items.map(link)}</ul>
          </details>
        ))}
        <ul>{contents.filter((entry) => entry.kind !== "issue").map(link)}</ul>
      </>
    ) : (
      <ul className="space-y-0.5">{contents.map(link)}</ul>
    );
  const otherPart = (page: number) => {
    const entries = parts!.contents.filter(
      ({ entry, page: at }) =>
        at === page && (entry.kind === "issue" || entry.level <= 2),
    );
    return (
      <details className="reader-group" key={page}>
        <summary>
          <span>
            Part {page + 1} · {parts!.titles[page]}
          </span>
          <span>{entries.length}</span>
        </summary>
        <ul className="space-y-0.5">
          <li>
            <button
              type="button"
              className="toc-link toc-h2 w-full text-left"
              onClick={() => parts!.open(page)}
            >
              Open part {page + 1}
            </button>
          </li>
          {entries.map(({ entry }) => (
            <li key={entry.id}>
              <button
                type="button"
                className={`toc-link w-full text-left ${entry.kind === "issue" ? "toc-issue" : entry.level === 1 ? "toc-h1" : "toc-h2"}`}
                onClick={() => parts!.open(page, entry)}
              >
                {entry.kind === "issue" && (
                  <span className="toc-issue-number">#{entry.number}</span>
                )}
                <span>{entry.text}</span>
              </button>
            </li>
          ))}
        </ul>
      </details>
    );
  };
  return (
    <>
      {/* Table of contents */}
      {compact && shown && (
        <button
          ref={contentsToggle}
          type="button"
          aria-expanded={outlineVisible}
          aria-controls={outlineId}
          onClick={() => setCompactContentsOpen((value) => !value)}
          className="reader-contents-toggle"
        >
          {heading} <span aria-hidden="true">{outlineVisible ? "−" : "+"}</span>
        </button>
      )}
      {shown && outlineVisible && (
        <nav
          id={outlineId}
          aria-label="Table of contents"
          className={`toc-nav relative ${compact ? "toc-compact" : ""}`}
          style={{ width: compact ? "100%" : contentsWidth }}
        >
          <div className="mb-4 flex items-center justify-between gap-2">
            <h4 className="text-ui-label font-semibold text-ink">{heading}</h4>
            {summary && (
              <span className="ml-auto text-ui-meta tabular-nums text-ink-muted">
                {summary}
              </span>
            )}
            <IconButton size="sm" label="Hide contents" onClick={hideContents}>
              <Icon name="chevron-left" className="h-3.5 w-3.5" />
            </IconButton>
          </div>
          {canGroup && (
            <SegmentedControl
              label="Group contents"
              value={byTopic ? "topic" : "report"}
              options={[
                { value: "report", label: "Report order" },
                { value: "topic", label: "By topic" },
              ]}
              onChange={(value) => setByTopic(value === "topic")}
              className="mb-4 w-full [&>button]:flex-1"
            />
          )}
          {parts
            ? parts.titles.map((title, page) =>
                page === parts.current ? (
                  <section
                    key={page}
                    aria-label={`Part ${page + 1}, on screen`}
                  >
                    <h5 className="toc-part">
                      Part {page + 1} · {title}
                    </h5>
                    {currentList}
                  </section>
                ) : (
                  otherPart(page)
                ),
              )
            : currentList}
          <ContextMenu menu={entryMenu} label="Contents entry actions">
            {menuEntry && (
              <>
                <MenuItem
                  onSelect={() => {
                    // The entry's own link scrolls the report and moves focus
                    // there, once the menu has handed focus back to the link.
                    const link = entryMenu.anchor.current;
                    requestAnimationFrame(() => link?.click());
                  }}
                >
                  Go to
                </MenuItem>
                <MenuItem
                  onSelect={() => void copyText(menuEntry.text, "heading")}
                >
                  Copy heading text
                </MenuItem>
              </>
            )}
          </ContextMenu>
          {!compact && (
            <ResizeHandle
              minRemaining={420}
              currentWidth={contentsWidth}
              defaultWidth={240}
              label="Resize table of contents"
              min={184}
              max={360}
              onResize={setContentsWidth}
            />
          )}
        </nav>
      )}
      {shown && !outlineVisible && (
        <nav id={outlineId} aria-label="Table of contents" hidden />
      )}
      {shown && !compact && !contentsOpen && (
        <Tooltip label="Show contents" side="right">
          <button
            type="button"
            onClick={() => setContentsOpen(true)}
            ref={contentsToggle}
            aria-label="Show contents"
            aria-expanded={false}
            aria-controls={outlineId}
            className="flex w-10 shrink-0 items-start justify-center border-r border-line pt-5 text-ink-muted
                       hover:bg-sunken hover:text-ink
                       focus-visible:-outline-offset-2"
          >
            <Icon name="notes" className="h-4 w-4" />
          </button>
        </Tooltip>
      )}
    </>
  );
}
