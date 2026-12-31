import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import { MenuItem } from "../ui/Menu";
import Notice from "../ui/Notice";
import Select from "../ui/Select";
import TextField from "../ui/TextField";
import Tooltip from "../ui/Tooltip";
import ResizeHandle from "./ResizeHandle";
import SegmentedControl from "../ui/SegmentedControl";
import { Icon } from "../ui/icons";
import {
  filterLogs,
  fmtTokens,
  isError,
  hasTokenUsage,
  logText,
  mixesCalls,
  sessionName,
  summarizeLogs,
  usageDescription,
  type LogLevelFilter,
} from "../lib/consolePresentation";
import { CLIPBOARD_FAILED, copyToClipboard } from "../lib/clipboard";
import useConsoleSize from "./console/useConsoleSize";
import { ConsoleDockControls } from "./console/ConsoleWorkspace";
import SessionOutput from "./console/SessionOutput";
import RequestDetails from "./console/RequestDetails";
import TokenUsage from "./console/TokenUsage";
import LogLines from "./console/LogLines";
import { useState, useMemo, useRef, useEffect, useCallback } from "react";
import type { LogEntry, UsageState } from "../lib/reviewRuntimeTypes";

interface Props {
  logs: LogEntry[];
  usage: UsageState;
  /** True only while the foreground or batch run that owns these logs is active. */
  active?: boolean;
  runId?: string | null;
  initialView?: "activity" | "output";
}

/** The first rendered line while paused, under the filter it was taken with. */
interface WindowAnchor {
  entry: LogEntry;
  filter: string;
}

const MAX_RENDERED_LOG_LINES = 600;

/** The activity log where the run page is not shown. It matches the run page's
 *  ActivityLog (review-run/ActivityLog.tsx) in look and words: search, the
 *  "Show lines" level filter, copy, and "Jump to newest" once
 *  the reader scrolls up. Clock times are in its View menu. It adds what only
 *  this view needs: a filter for one model call, each call's request and output, token totals, jump-to-error
 *  and docking. Internally a model call is a log "session"; the screen never
 *  says so. */
export default function Console({
  logs,
  usage,
  active = true,
  runId,
  initialView = "activity",
}: Props) {
  const [open, setOpen] = useState(true);
  const [view, setView] = useState(initialView);
  const { panelRef, position, min, max, size, side, resize } =
    useConsoleSize(open);
  const [selectedSession, setSelectedSession] = useState<number | "master">(
    "master",
  );
  const [search, setSearch] = useState("");
  const [level, setLevel] = useState<LogLevelFilter>("all");
  const [showTimestamps, setShowTimestamps] = useState(false);
  const [copied, setCopied] = useState(false);
  const [copyError, setCopyError] = useState<string | null>(null);
  // Auto-follow the tail unless the user scrolls up.
  const [follow, setFollow] = useState(true);
  // While paused, the rendered window starts at this line, so appended lines
  // neither slide the text being read nor push it out of the window.
  const [anchor, setAnchor] = useState<WindowAnchor | null>(null);
  // Each "jump to first error" request scrolls exactly once.
  const [errorJump, setErrorJump] = useState(0);

  const scrollRef = useRef<HTMLDivElement>(null);
  const endRef = useRef<HTMLDivElement>(null);
  // Build the session summary and global error count in one pass. This runs
  // whenever the buffered log snapshot changes, so avoid separate full-log
  // scans for header metadata.
  const { sessions, errorCount } = useMemo(() => summarizeLogs(logs), [logs]);

  // A stale selection (previous run's session id) falls back to the master view.
  const activeSession =
    selectedSession !== "master" &&
    !sessions.some((s) => s.id === selectedSession)
      ? "master"
      : selectedSession;
  const activeRequest =
    activeSession === "master"
      ? undefined
      : sessions.find((session) => session.id === activeSession)?.request;
  const activeUsage =
    activeSession === "master" ? undefined : usage.bySession[activeSession];
  // Run totals sit above the master log; a selected call's usage lives in its
  // request card, or in the same strip when the call reported no request.
  const stripUsage =
    activeSession === "master"
      ? usage.total
      : activeRequest
        ? undefined
        : activeUsage;

  const needle = search.trim().toLowerCase();
  const visibleLogs = useMemo(
    () => filterLogs(logs, activeSession, level, needle),
    [logs, activeSession, level, needle],
  );
  // The all-sessions view names each line's call, even once a search narrows
  // it to one call; a single session's view does not repeat its own name.
  const labelled = useMemo(
    () => activeSession === "master" && mixesCalls(logs),
    [activeSession, logs],
  );

  // Following shows the newest lines. Paused, the window stays at its anchor;
  // a filter change re-anchors at the new tail.
  const filterKey = JSON.stringify([activeSession, level, needle]);
  const anchorEntry =
    !follow && anchor?.filter === filterKey ? anchor.entry : null;
  const windowStart = useMemo(() => {
    const overflow = visibleLogs.length - MAX_RENDERED_LOG_LINES;
    if (overflow <= 0) return 0;
    if (!anchorEntry) return overflow;
    const index = visibleLogs.indexOf(anchorEntry);
    // The anchor can drop out of the bounded log buffer. Keep the oldest
    // retained lines in view rather than jumping to the tail.
    return index < 0 ? 0 : Math.min(index, overflow);
  }, [visibleLogs, anchorEntry]);
  const renderedLogs = useMemo(
    () => visibleLogs.slice(windowStart, windowStart + MAX_RENDERED_LOG_LINES),
    [visibleLogs, windowStart],
  );
  const laterLines = visibleLogs.length - windowStart - renderedLogs.length;

  // Pin the window where following stopped (scrolling up, choosing a session,
  // or filtering while paused).
  useEffect(() => {
    if (!follow && !anchorEntry && renderedLogs.length > 0)
      setAnchor({ entry: renderedLogs[0], filter: filterKey });
  }, [follow, anchorEntry, renderedLogs, filterKey]);

  // Auto-scroll to the tail when following; disabled once the user scrolls up.
  useEffect(() => {
    const element = scrollRef.current;
    if (open && follow && element) element.scrollTop = element.scrollHeight;
  }, [renderedLogs, open, follow]);

  // Only on request: new log lines must not pull the reader back to the error.
  useEffect(() => {
    if (errorJump === 0) return;
    scrollRef.current
      ?.querySelector<HTMLElement>("[data-error='1']")
      ?.scrollIntoView?.({ block: "center" });
  }, [errorJump]);

  const resumeFollowing = useCallback(() => {
    setFollow(true);
    setAnchor(null);
  }, []);

  const onScroll = useCallback(() => {
    const el = scrollRef.current;
    if (!el) return;
    const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
    if (atBottom) resumeFollowing();
    else setFollow(false);
  }, [resumeFollowing]);

  const jumpToFirstError = useCallback(() => {
    // The count covers the whole log. When the session, level or search hides
    // every error, clear them so the button still leads somewhere.
    const filtered = visibleLogs.some(isError);
    const lines = filtered ? visibleLogs : logs;
    const firstError = lines.findIndex(isError);
    if (firstError < 0) return;
    if (!filtered) {
      setSelectedSession("master");
      setLevel("all");
      setSearch("");
    }
    // Start the window at the error, or at the final full window when the
    // error is among the newest lines.
    const start = Math.max(
      0,
      Math.min(firstError, lines.length - MAX_RENDERED_LOG_LINES),
    );
    setOpen(true);
    setView("activity");
    setFollow(false);
    setAnchor({
      entry: lines[start],
      filter: filtered ? filterKey : JSON.stringify(["master", "all", ""]),
    });
    setErrorJump((count) => count + 1);
  }, [visibleLogs, logs, filterKey]);

  const visibleText = useCallback(
    () => logText(visibleLogs, showTimestamps, labelled),
    [visibleLogs, showTimestamps, labelled],
  );

  const copyText = useCallback(async (text: string) => {
    const copied = await copyToClipboard(text);
    setCopyError(copied ? null : CLIPBOARD_FAILED);
    return copied;
  }, []);

  const copyAll = useCallback(async () => {
    if (await copyText(visibleText())) {
      setCopied(true);
      setTimeout(() => setCopied(false), 1500);
    }
  }, [copyText, visibleText]);

  return (
    <div
      ref={panelRef}
      data-testid="console-panel"
      className="console-panel relative flex shrink-0 flex-col border-t border-line bg-surface text-ink"
      data-position={position}
      style={open ? (side ? { width: size } : { height: size }) : undefined}
    >
      {open && (
        <ResizeHandle
          label="Resize activity log"
          currentWidth={size}
          defaultWidth={side ? 440 : 240}
          min={min}
          max={max}
          edge={
            position === "left"
              ? "right"
              : position === "right"
                ? "left"
                : "top"
          }
          minRemaining={side ? 360 : 96}
          onResize={resize}
        />
      )}
      <div className="flex shrink-0 flex-wrap items-center justify-between gap-x-3 gap-y-1 border-b border-line bg-sunken px-3 py-1.5 text-ui-meta text-ink-muted">
        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
          <ConsoleDockControls>
            {open && view === "activity" && (
              <MenuItem
                checked={showTimestamps}
                onSelect={() => setShowTimestamps((value) => !value)}
              >
                Show times
              </MenuItem>
            )}
          </ConsoleDockControls>
          <button
            onClick={() => setOpen(!open)}
            aria-expanded={open}
            className="flex shrink-0 cursor-pointer select-none items-center gap-1.5 rounded-ui-xs font-medium text-ink transition-colors hover:text-ink"
          >
            <Icon
              name="chevron-right"
              size="sm"
              className={`transition-transform ${open ? "rotate-90" : ""}`}
            />
            <span>Activity log</span>
          </button>
          <SegmentedControl
            label="Log view"
            value={view}
            options={[
              { value: "output", label: "Output" },
              { value: "activity", label: "Activity" },
            ]}
            onChange={(next) => {
              setView(next);
              setOpen(true);
            }}
          />
          {view === "activity" && sessions.length > 0 && (
            <Select
              label="Model call"
              size="sm"
              className="w-48 max-w-full"
              value={
                activeSession === "master" ? "master" : String(activeSession)
              }
              onChange={(value) => {
                const next = value === "master" ? "master" : Number(value);
                setSelectedSession(next);
                if (next !== "master") {
                  setFollow(false);
                  scrollRef.current?.scrollTo?.({ top: 0 });
                }
              }}
              options={[
                {
                  value: "master",
                  label: `All model calls (${sessions.length})`,
                },
                ...sessions.map((s) => ({
                  value: String(s.id),
                  label: sessionName(s.label, s.request),
                  badge: s.hasError ? "Error" : undefined,
                })),
              ]}
            />
          )}
          {open && view === "activity" && (
            <>
              <TextField
                type="search"
                label="Search activity"
                hideLabel
                placeholder="Search"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                className="w-36 max-w-full"
                inputClassName="h-7 text-ui-meta"
              />
              <SegmentedControl
                label="Show lines"
                value={level}
                options={[
                  { value: "all", label: "All" },
                  { value: "warn", label: "Warnings" },
                  { value: "error", label: "Errors" },
                ]}
                onChange={setLevel}
              />
            </>
          )}
        </div>

        {view === "activity" && (
          <div className="ml-auto flex shrink-0 items-center justify-end gap-2 tabular-nums">
            {!open && hasTokenUsage(usage.total) && (
              <Tooltip label={usageDescription(usage.total)}>
                <span className="text-ink-muted" tabIndex={0}>
                  {fmtTokens(usage.total.input)} →{" "}
                  {fmtTokens(usage.total.output)} tokens
                </span>
              </Tooltip>
            )}
            {errorCount > 0 && (
              <Tooltip label="Scroll to the first error">
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={jumpToFirstError}
                  className="text-danger"
                >
                  {errorCount} {errorCount === 1 ? "error" : "errors"}
                </Button>
              </Tooltip>
            )}
            <Tooltip
              label={
                activeSession === "master"
                  ? "Copy all shown lines"
                  : "Copy this model call’s lines"
              }
            >
              <Button
                size="sm"
                onClick={copyAll}
                disabled={visibleLogs.length === 0}
              >
                {copied ? "Copied" : "Copy"}
              </Button>
            </Tooltip>
          </div>
        )}
      </div>

      {open &&
        view === "activity" &&
        stripUsage &&
        hasTokenUsage(stripUsage) && (
          <div className="shrink-0 border-b border-line px-3 py-1.5 text-ui-meta">
            <TokenUsage
              usage={stripUsage}
              label={activeSession === "master" ? "Review total" : "Tokens"}
            />
          </div>
        )}

      {copyError && (
        <Notice tone="error" role="alert" className="mx-3 my-1.5 shrink-0">
          <p>{copyError}</p>
        </Notice>
      )}

      {open && view === "output" && (
        <SessionOutput
          sessions={sessions}
          selected={activeSession}
          onSelect={setSelectedSession}
          active={active}
          runId={runId}
          copyText={copyText}
        />
      )}
      {open && view === "activity" && (
        <div
          ref={scrollRef}
          onScroll={onScroll}
          className="relative min-h-0 flex-1 overflow-auto px-3 py-2"
        >
          {activeRequest && (
            <RequestDetails
              key={String(activeSession)}
              request={activeRequest}
              usage={activeUsage}
              copyText={copyText}
            />
          )}
          {visibleLogs.length > renderedLogs.length && (
            <div
              role="status"
              className="mb-1 font-mono text-ui-meta text-ink-muted"
            >
              Showing {renderedLogs.length} of {visibleLogs.length} matching
              lines. Copy includes all.
            </div>
          )}
          {visibleLogs.length === 0 && !activeRequest && (
            <EmptyState
              compact
              title={
                level !== "all" || needle
                  ? "No matches."
                  : "Nothing logged yet."
              }
            />
          )}
          <LogLines
            lines={renderedLogs}
            firstKey={windowStart}
            labelled={labelled}
            timestamps={showTimestamps}
            copyText={copyText}
            allText={visibleText}
          >
            <span ref={endRef} className="block" />
          </LogLines>
          {!follow && (
            <Button
              size="sm"
              onClick={resumeFollowing}
              className="sticky bottom-2 left-1/2 float-right mr-2 -translate-x-1/2 bg-raised shadow-ui-2"
            >
              Jump to newest
              {laterLines > 0 &&
                ` · ${laterLines} more ${laterLines === 1 ? "line" : "lines"}`}
            </Button>
          )}
        </div>
      )}
    </div>
  );
}
