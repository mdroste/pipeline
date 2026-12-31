import type { Dispatch, SetStateAction } from "react";
import Fold from "../../ui/Fold";
import { Icon } from "../../ui/icons";
import SegmentedControl from "../../ui/SegmentedControl";
import type { ReaderFinding } from "./ReviewReader";
import type { ReportNavigationEntry } from "../../lib/reportNavigation";
import { copyText } from "../../lib/clipboard";
import { ContextMenu, MenuItem, useContextMenu } from "../../ui";
import ContentsPane from "./ContentsPane";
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
  open: boolean;
  setOpen: (open: boolean) => void;
  anchorPrefix: string;
  activeAnchor: string | null;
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
  open,
  setOpen,
  anchorPrefix,
  activeAnchor,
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
    const label = index.get(anchorPrefix + entry.id)?.shortTitle;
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
            {decision === "accept" && (
              <Icon
                size="sm"
                name="check"
                className="ml-1.5 inline text-success"
              />
            )}
            {decision && (
              <span className="sr-only">
                {decision === "accept" ? ", used" : ", kept as it is"}
              </span>
            )}
          </span>
        </a>
      </li>
    );
  }
  if (!contents.length && !parts) return null;
  const currentList =
    canGroup && byTopic ? (
      <>
        {Array.from(topics, ([topic, items]) => (
          <Fold
            key={topic}
            variant="row"
            title={topic}
            detail={String(items.length)}
            open
          >
            <ul>{items.map(link)}</ul>
          </Fold>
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
      <Fold
        key={page}
        variant="row"
        title={`Part ${page + 1} · ${parts!.titles[page]}`}
        detail={String(entries.length)}
      >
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
      </Fold>
    );
  };
  return (
    <ContentsPane
      compact={compact}
      open={open}
      setOpen={setOpen}
      summary={summary}
    >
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
              <section key={page} aria-label={`Part ${page + 1}, on screen`}>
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
            <MenuItem onSelect={() => void copyText(menuEntry.text, "heading")}>
              Copy heading text
            </MenuItem>
          </>
        )}
      </ContextMenu>
    </ContentsPane>
  );
}
