import { useEffect, useMemo, useRef, useState } from "react";
import Button from "../../ui/Button";
import SegmentedControl from "../../ui/SegmentedControl";
import LogLines from "../console/LogLines";
import {
  filterLogs,
  logText,
  type LogLevelFilter,
} from "../../lib/consolePresentation";
import { copyToClipboard } from "../../lib/clipboard";
import type { LogEntry } from "../../lib/reviewRuntimeTypes";

/** Lines drawn at once; the newest are kept while following. */
const MAX_LINES = 600;

const LEVELS = [
  { value: "all" as const, label: "All" },
  { value: "warn" as const, label: "Warnings" },
  { value: "error" as const, label: "Errors" },
];

/**
 * A step's log lines, or the whole run's: level filter, search, clock times
 * and copy. It follows new lines until the reader scrolls up, and the lines
 * being read stay put while more arrive.
 */
export default function ActivityLog({
  lines,
  empty,
}: {
  lines: LogEntry[];
  /** Shown when the step has written nothing yet. */
  empty: string;
}) {
  const [level, setLevel] = useState<LogLevelFilter>("all");
  const [search, setSearch] = useState("");
  const [timestamps, setTimestamps] = useState(false);
  const [follow, setFollow] = useState(true);
  const [anchor, setAnchor] = useState<LogEntry | null>(null);
  const [copied, setCopied] = useState<"idle" | "copied" | "failed">("idle");
  const scroller = useRef<HTMLDivElement>(null);

  const visible = useMemo(
    () => filterLogs(lines, "master", level, search),
    [lines, level, search],
  );
  const start = useMemo(() => {
    const overflow = visible.length - MAX_LINES;
    if (overflow <= 0) return 0;
    if (follow || !anchor) return overflow;
    const index = visible.indexOf(anchor);
    return index < 0 ? 0 : Math.min(index, overflow);
  }, [visible, follow, anchor]);
  const shown = visible.slice(start, start + MAX_LINES);

  useEffect(() => {
    if (!follow) {
      if (!anchor && shown.length > 0) setAnchor(shown[0]);
      return;
    }
    if (anchor) setAnchor(null);
    const element = scroller.current;
    if (element) element.scrollTop = element.scrollHeight;
  }, [shown, follow, anchor]);

  useEffect(() => {
    if (copied === "idle") return;
    const timer = setTimeout(() => setCopied("idle"), 1600);
    return () => clearTimeout(timer);
  }, [copied]);

  const copyText = (text: string) => copyToClipboard(text);
  const filtered = level !== "all" || search.trim().length > 0;

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex flex-wrap items-center gap-2 border-b border-line px-6 py-2">
        <input
          type="search"
          aria-label="Search activity"
          placeholder="Search"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          className="ui-input h-7 w-44 text-xs"
        />
        <SegmentedControl
          label="Show lines"
          value={level}
          options={LEVELS}
          onChange={setLevel}
        />
        <Button
          size="sm"
          variant="quiet"
          aria-pressed={timestamps}
          onClick={() => setTimestamps((value) => !value)}
        >
          Times
        </Button>
        <span className="ml-auto flex items-center gap-2">
          {!follow && (
            <Button size="sm" variant="quiet" onClick={() => setFollow(true)}>
              Jump to newest
            </Button>
          )}
          <Button
            size="sm"
            disabled={visible.length === 0}
            onClick={async () =>
              setCopied(
                (await copyText(logText(visible, timestamps)))
                  ? "copied"
                  : "failed",
              )
            }
          >
            {copied === "copied"
              ? "Copied"
              : copied === "failed"
                ? "Copy failed"
                : "Copy"}
          </Button>
        </span>
      </div>
      <div
        ref={scroller}
        className="min-h-0 flex-1 overflow-auto px-6 py-3"
        onScroll={() => {
          const element = scroller.current;
          if (!element) return;
          const atEnd =
            element.scrollHeight - element.scrollTop - element.clientHeight <
            24;
          if (atEnd !== follow) setFollow(atEnd);
        }}
      >
        {visible.length === 0 ? (
          <p className="py-6 text-sm text-ink-muted">
            {filtered ? "No lines match." : empty}
          </p>
        ) : (
          <>
            {start > 0 && (
              <p className="mb-2 text-xs text-ink-muted">
                {start} earlier {start === 1 ? "line" : "lines"} not shown.
              </p>
            )}
            <LogLines
              lines={shown}
              firstKey={start}
              timestamps={timestamps}
              copyText={copyText}
              allText={() => logText(visible, timestamps)}
            />
          </>
        )}
      </div>
    </div>
  );
}
