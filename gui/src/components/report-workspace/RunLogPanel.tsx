import Spinner from "../../ui/Spinner";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import Tooltip from "../../ui/Tooltip";
import { useCallback, useEffect, useMemo, useState } from "react";
import IconButton from "../../ui/IconButton";
import SegmentedControl from "../../ui/SegmentedControl";
import { Icon } from "../../ui/icons";
import LogLines from "../console/LogLines";
import ReportIssueLink from "../ReportIssueLink";
import { artifactClient } from "../../lib/artifactClient";
import { reviewStepLabel } from "../../lib/autoReview";
import type { RunManifest } from "../../lib/artifactTypes";
import { CLIPBOARD_FAILED, copyToClipboard } from "../../lib/clipboard";
import {
  capitalize,
  filterLogs,
  fmtTokens,
  hasTokenUsage,
  isError,
  isWarn,
  logText,
  mixesCalls,
  parseRunLog,
  sessionName,
  summarizeLogs,
  usageDescription,
  type LogLevelFilter,
} from "../../lib/consolePresentation";
import { formatRunDuration, type RunProvenance } from "../../lib/runProvenance";
import { Stat } from "./DetailParts";
import type { LogEntry } from "../../lib/reviewRuntimeTypes";
import { LOG_MAX } from "../../lib/runViews";
import { SHOW_IN_FOLDER } from "../../lib/platform";
import type { PipelineReport, StepOutput } from "../../lib/reviewTypes";
import { RUN_LOG_PATH, type LiveRunLog } from "./types";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** Lines drawn at once; more come in pages of the same size. */
const LOG_PAGE = 600;

type Loaded =
  | { status: "idle" }
  | { status: "loading" }
  | { status: "ready"; logs: LogEntry[]; text: string; truncated: boolean }
  | { status: "error"; message: string };

/** "Step: Technical [Section 2 · Codex]" names the step "Technical". */
function stepOfSession(label: string): string {
  return label
    .replace(/^(Step|Merge):\s*/, "")
    .replace(/\s*\[[^\]]*\]/g, "")
    .trim()
    .toLowerCase();
}

/** Elapsed time as m:ss, or h:mm:ss past an hour. */
function elapsed(ms: number): string {
  const total = Math.max(0, Math.round(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = String(total % 60).padStart(2, "0");
  return hours
    ? `${hours}:${String(minutes).padStart(2, "0")}:${seconds}`
    : `${minutes}:${seconds}`;
}

const counted = (count: number, one: string) =>
  `${count} ${count === 1 ? one : `${one}s`}`;

/**
 * The finished run's log: what each step did and when. A run that just
 * finished passes the log the console followed; a saved run reads
 * `logs/run.log`, which has the lines but not the request details.
 */
export default function RunLogPanel({
  runId,
  live,
  savedLog,
  provenance,
  report,
  runManifest,
  onOpenSource,
}: {
  runId?: string | null;
  live?: LiveRunLog | null;
  /** Whether the run's manifest lists its log file. */
  savedLog: boolean;
  provenance: RunProvenance | null;
  report: PipelineReport | null;
  runManifest: RunManifest | null;
  /** Open a saved file in Sources. */
  onOpenSource?: (relPath: string) => void;
}) {
  // The console keeps the newest LOG_MAX lines. A run that filled it reads
  // the saved file, which starts at the beginning.
  const useLive =
    !!live &&
    live.logs.length > 0 &&
    (live.logs.length < LOG_MAX || !savedLog || !runId);
  const [loaded, setLoaded] = useState<Loaded>({ status: "idle" });
  const [attempt, setAttempt] = useState(0);
  const started = provenance?.started;

  useEffect(() => {
    if (useLive || !runId || !savedLog) return;
    let current = true;
    setLoaded({ status: "loading" });
    artifactClient.read(runId, RUN_LOG_PATH).then(
      (content) => {
        if (!current) return;
        const text = content.text ?? "";
        const day = started ? new Date(started) : new Date();
        setLoaded({
          status: "ready",
          text,
          truncated: content.truncated,
          logs: parseRunLog(
            text,
            Number.isNaN(day.getTime()) ? new Date() : day,
          ),
        });
      },
      (error) => {
        if (current)
          setLoaded({ status: "error", message: workbenchErrorMessage(error) });
      },
    );
    return () => {
      current = false;
    };
  }, [attempt, runId, savedLog, started, useLive]);

  const logs = useLive
    ? live.logs
    : loaded.status === "ready"
      ? loaded.logs
      : null;

  const { sessions, errorCount } = useMemo(
    () => summarizeLogs(logs ?? []),
    [logs],
  );
  const timing = useMemo(() => {
    const steps = new Map<
      number,
      { start: number; end: number; warnings: number; errors: number }
    >();
    let warnings = 0;
    for (const entry of logs ?? []) {
      const warn = !isError(entry) && isWarn(entry);
      if (warn) warnings++;
      if (entry.session == null) continue;
      const step = steps.get(entry.session) ?? {
        start: entry.t,
        end: entry.t,
        warnings: 0,
        errors: 0,
      };
      step.end = entry.t;
      if (warn) step.warnings++;
      if (isError(entry)) step.errors++;
      steps.set(entry.session, step);
    }
    const start = logs?.[0]?.t ?? 0;
    const end = logs?.[logs.length - 1]?.t ?? start;
    return { steps, warnings, start, span: Math.max(1000, end - start) };
  }, [logs]);

  // Saved runs know each step's model and usage from the report.
  const stepOutputs = useMemo(() => {
    const byName = new Map<string, StepOutput>();
    for (const output of report?.step_outputs ?? [])
      if (!output.skipped)
        byName.set(output.step_label.trim().toLowerCase(), output);
    return byName;
  }, [report]);
  // The log names steps by their saved labels. Show the last Paper Review
  // steps under the names the preview and progress views used.
  const displayName = useMemo(() => {
    const aliases = (report?.step_outputs ?? []).flatMap((output) => {
      const alias = reviewStepLabel(output.step_id, output.step_label);
      return alias === output.step_label ? [] : [[output.step_label, alias]];
    });
    return (name: string) => {
      for (const [saved, alias] of aliases)
        if (name.startsWith(saved)) return alias + name.slice(saved.length);
      return name;
    };
  }, [report]);
  const sessionsPerStep = useMemo(() => {
    const counts = new Map<string, number>();
    for (const session of sessions) {
      const name = stepOfSession(session.label);
      counts.set(name, (counts.get(name) ?? 0) + 1);
    }
    return counts;
  }, [sessions]);

  const [selected, setSelected] = useState<number | "master">("master");
  const activeSession =
    selected !== "master" && !sessions.some((s) => s.id === selected)
      ? "master"
      : selected;
  const session =
    activeSession === "master"
      ? undefined
      : sessions.find((s) => s.id === activeSession);
  const stepName = session ? stepOfSession(session.label) : "";
  const stepOutput = session ? stepOutputs.get(stepName) : undefined;
  const savedResponse = session
    ? runManifest?.artifacts.find(
        (artifact) =>
          artifact.group === "step" &&
          artifact.label.trim().toLowerCase() === stepName,
      )
    : undefined;

  const [level, setLevel] = useState<LogLevelFilter>("all");
  const [search, setSearch] = useState("");
  const [timestamps, setTimestamps] = useState(true);
  const visible = useMemo(
    () => filterLogs(logs ?? [], activeSession, level, search),
    [logs, activeSession, level, search],
  );
  // As in the live console: name each line's call in the all-sessions view.
  const labelled = useMemo(
    () => activeSession === "master" && mixesCalls(logs ?? []),
    [activeSession, logs],
  );
  const filterKey = JSON.stringify([activeSession, level, search.trim()]);
  const [page, setPage] = useState({ key: filterKey, count: LOG_PAGE });
  const shown = page.key === filterKey ? page.count : LOG_PAGE;
  const rendered = useMemo(() => visible.slice(0, shown), [visible, shown]);

  const [copied, setCopied] = useState<"all" | "shown" | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const copy = useCallback(async (text: string, what?: "all" | "shown") => {
    const ok = await copyToClipboard(text);
    setProblem(ok ? null : CLIPBOARD_FAILED);
    if (ok && what) {
      setCopied(what);
      setTimeout(() => setCopied(null), 1500);
    }
    return ok;
  }, []);
  const reveal = () => {
    if (!runId) return;
    artifactClient.reveal(runId, RUN_LOG_PATH).then(
      () => setProblem(null),
      (error) =>
        setProblem(
          `Couldn't show the log file. ${workbenchErrorMessage(error)}`,
        ),
    );
  };

  if (!logs) {
    if (loaded.status === "error")
      return (
        <div className="flex h-full flex-col items-center justify-center p-8">
          <Notice
            role="alert"
            tone="error"
            title="Couldn't read the activity log."
            className="max-w-md"
            action={
              <Button
                size="sm"
                onClick={() => setAttempt((count) => count + 1)}
              >
                Retry
              </Button>
            }
          >
            <p>{loaded.message}</p>
          </Notice>
          <ReportIssueLink />
        </div>
      );
    if (loaded.status === "loading" || (savedLog && runId))
      return <Spinner label="Loading activity log…" />;
  }
  if (!logs?.length)
    return (
      <div className="flex h-full items-center justify-center p-8">
        <EmptyState title="This review didn't save an activity log." />
      </div>
    );

  const usage = useLive ? live.usage : null;
  const modelCalls = usage
    ? usage.total.modelRoundTrips
    : (report?.step_outputs ?? []).reduce(
        (sum, output) => sum + (output.model_round_trips ?? 0),
        0,
      );
  const tokens = usage
    ? hasTokenUsage(usage.total)
      ? { input: usage.total.input, output: usage.total.output }
      : null
    : provenance &&
        provenance.totals.input_tokens + provenance.totals.output_tokens > 0
      ? {
          input: provenance.totals.input_tokens,
          output: provenance.totals.output_tokens,
        }
      : null;
  const duration = provenance?.duration_secs
    ? formatRunDuration(provenance.duration_secs)
    : elapsed(timing.span);

  const sessionUsage =
    session && usage ? usage.bySession[session.id] : undefined;
  const stepTokens =
    sessionUsage && hasTokenUsage(sessionUsage)
      ? { input: sessionUsage.input, output: sessionUsage.output }
      : stepOutput &&
          sessionsPerStep.get(stepName) === 1 &&
          (stepOutput.input_tokens ?? 0) + (stepOutput.output_tokens ?? 0) > 0
        ? {
            input: stepOutput.input_tokens ?? 0,
            output: stepOutput.output_tokens ?? 0,
          }
        : null;
  const stepTiming = session ? timing.steps.get(session.id) : undefined;
  const stepFacts = session
    ? [
        session.request
          ? [
              session.request.provider_label,
              session.request.transport.toUpperCase(),
              session.request.model,
            ].join(" · ")
          : [
              stepOutput?.provider && capitalize(stepOutput.provider),
              stepOutput?.model,
            ]
              .filter(Boolean)
              .join(" · "),
        stepTiming ? elapsed(stepTiming.end - stepTiming.start) : "",
        stepTokens
          ? `${fmtTokens(stepTokens.input)} → ${fmtTokens(stepTokens.output)} tokens`
          : "",
      ].filter(Boolean)
    : [counted(sessions.length, "step"), counted(logs.length, "line")];

  const warningsShown =
    activeSession === "master" ? timing.warnings : (stepTiming?.warnings ?? 0);
  const errorsShown =
    activeSession === "master" ? errorCount : (stepTiming?.errors ?? 0);

  const stepRow = (
    id: number | "master",
    name: string,
    start: number,
    end: number,
    warnings: number,
    errors: number,
  ) => {
    const on = id === activeSession;
    const left = ((start - timing.start) / timing.span) * 100;
    const width = Math.max(((end - start) / timing.span) * 100, 1);
    return (
      <li key={id}>
        <button
          type="button"
          aria-pressed={on}
          onClick={() => setSelected(id)}
          className={`flex h-8 w-full items-center gap-3 rounded-md px-2.5 text-left text-ui-label transition-colors focus-visible:-outline-offset-2 ${
            on
              ? "bg-sunken font-medium text-ink"
              : "text-ink-muted hover:bg-sunken hover:text-ink"
          }`}
        >
          <span className="min-w-0 flex-1 truncate" title={name}>
            {name}
            {errors > 0 ? (
              <span className="text-danger"> · {counted(errors, "error")}</span>
            ) : warnings > 0 ? (
              <span className="text-warning">
                {" "}
                · {counted(warnings, "warning")}
              </span>
            ) : null}
          </span>
          <span
            aria-hidden="true"
            className="relative hidden h-1.5 w-28 shrink-0 rounded-full bg-line sm:block"
          >
            <span
              className={`absolute inset-y-0 rounded-full ${
                id === "master"
                  ? "bg-ink-muted"
                  : errors > 0
                    ? "bg-danger"
                    : warnings > 0
                      ? "bg-warning"
                      : on
                        ? "bg-ink"
                        : "bg-ink-muted"
              }`}
              style={{ left: `${Math.min(left, 99)}%`, width: `${width}%` }}
            />
          </span>
          <span className="w-12 shrink-0 text-right tabular-nums">
            {elapsed(end - start)}
          </span>
        </button>
      </li>
    );
  };

  return (
    <div className="flex h-full min-h-0 flex-col">
      <div className="flex shrink-0 flex-wrap items-center gap-x-8 gap-y-2 border-b border-line px-[var(--ui-page-gutter)] py-3">
        <Stat value={duration} label="total time" />
        {modelCalls > 0 ? (
          <Stat value={modelCalls} label="model calls" />
        ) : (
          <Stat
            value={sessions.length}
            label={sessions.length === 1 ? "step" : "steps"}
          />
        )}
        <Stat
          value={
            <>
              {errorCount}
              {timing.warnings > 0 && (
                <span className="text-ui-label font-medium text-warning">
                  {" "}
                  · {counted(timing.warnings, "warning")}
                </span>
              )}
            </>
          }
          label={errorCount === 1 ? "error" : "errors"}
        />
        {tokens && (
          <Stat
            value={`${fmtTokens(tokens.input)} → ${fmtTokens(tokens.output)}`}
            label="input → output tokens"
            title={usage ? usageDescription(usage.total) : undefined}
          />
        )}
        <div className="ml-auto flex items-center gap-2">
          <Button
            size="sm"
            onClick={() =>
              void copy(
                !useLive && loaded.status === "ready"
                  ? loaded.text
                  : logText(logs, true),
                "all",
              )
            }
          >
            {copied === "all" ? "Copied" : "Copy full log"}
          </Button>
          {runId && savedLog && (
            <Button size="sm" onClick={reveal}>
              <Icon name="folder-open" className="h-3.5 w-3.5" />
              {SHOW_IN_FOLDER}
            </Button>
          )}
        </div>
      </div>
      {(problem ||
        (!useLive && loaded.status === "ready" && loaded.truncated)) && (
        <Notice
          role={problem ? "alert" : "status"}
          tone={problem ? "error" : "info"}
          className="shrink-0 rounded-none border-x-0 border-t-0 px-[var(--ui-page-gutter)] text-ui-meta"
        >
          {problem ??
            `This log is long, so only its first part is shown. ${SHOW_IN_FOLDER} opens the whole file.`}
        </Notice>
      )}

      <div className="flex min-h-0 flex-1 flex-col md:flex-row">
        <section
          aria-label="Steps"
          className="max-h-56 shrink-0 overflow-auto border-b border-line p-2 md:max-h-none md:w-[400px] md:border-b-0 md:border-r"
        >
          <div className="flex items-center gap-3 px-2.5 pb-1.5 text-ui-meta font-medium text-ink-muted">
            <span className="flex-1">Step</span>
            <span className="hidden w-28 shrink-0 justify-between sm:flex">
              <span>0:00</span>
              <span>{elapsed(timing.span)}</span>
            </span>
            <span className="w-12 shrink-0 text-right">Time</span>
          </div>
          <ul>
            {stepRow(
              "master",
              "Whole run",
              timing.start,
              timing.start + timing.span,
              timing.warnings,
              errorCount,
            )}
            {sessions.map((s) => {
              const step = timing.steps.get(s.id);
              return stepRow(
                s.id,
                // The heading names the provider; the list has no room.
                displayName(sessionName(s.label)),
                step?.start ?? timing.start,
                step?.end ?? timing.start,
                step?.warnings ?? 0,
                step?.errors ?? 0,
              );
            })}
          </ul>
        </section>

        <section
          aria-label="Step log"
          className="flex min-h-0 min-w-0 flex-1 flex-col"
        >
          <div className="shrink-0 border-b border-line px-4 py-3">
            <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
              <h2 className="text-ui-title font-semibold text-ink">
                {session
                  ? displayName(sessionName(session.label, session.request))
                  : "Whole run"}
              </h2>
              {savedResponse && onOpenSource && (
                <button
                  type="button"
                  className="rounded-sm text-ui-label font-medium text-ink underline decoration-line-strong underline-offset-2 hover:decoration-current"
                  onClick={() => onOpenSource(savedResponse.rel_path)}
                >
                  Open saved response
                </button>
              )}
            </div>
            {stepFacts.length > 0 && (
              <p className="mt-0.5 text-ui-meta text-ink-muted">
                {stepFacts.join(" · ")}
              </p>
            )}
            <div className="mt-2.5 flex flex-wrap items-center gap-2">
              <SegmentedControl
                label="Activity log level"
                value={level}
                options={[
                  { value: "all", label: "All" },
                  { value: "warn", label: `Warnings ${warningsShown}` },
                  { value: "error", label: `Errors ${errorsShown}` },
                ]}
                onChange={setLevel}
              />
              <input
                aria-label="Search the activity log"
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                placeholder="Search…"
                className="ui-input w-48 max-w-full placeholder:text-ink-muted"
              />
              <div className="ml-auto flex items-center gap-1">
                <IconButton
                  label="Show timestamps"
                  aria-pressed={timestamps}
                  size="sm"
                  onClick={() => setTimestamps((value) => !value)}
                  className={timestamps ? "ui-selected" : ""}
                >
                  <Icon name="clock" />
                </IconButton>
                <Tooltip label="Copy the lines shown">
                  <Button
                    size="sm"
                    disabled={visible.length === 0}
                    onClick={() =>
                      void copy(logText(visible, timestamps, labelled), "shown")
                    }
                  >
                    {copied === "shown" ? "Copied" : "Copy"}
                  </Button>
                </Tooltip>
              </div>
            </div>
          </div>
          <div className="min-h-0 flex-1 overflow-auto px-4 py-2">
            {visible.length === 0 ? (
              <EmptyState
                title="No matches."
                action={
                  <Button
                    size="sm"
                    onClick={() => {
                      setLevel("all");
                      setSearch("");
                    }}
                  >
                    Clear filters
                  </Button>
                }
              />
            ) : (
              <LogLines
                lines={rendered}
                labelled={labelled}
                timestamps={timestamps}
                copyText={copy}
              />
            )}
            {visible.length > rendered.length && (
              <div
                role="status"
                className="flex items-center gap-3 py-2 text-ui-meta text-ink-muted"
              >
                Showing {rendered.length} of {visible.length} lines. Copy
                includes all.
                <Button
                  size="sm"
                  onClick={() =>
                    setPage({ key: filterKey, count: shown + LOG_PAGE })
                  }
                >
                  Show more
                </Button>
              </div>
            )}
          </div>
        </section>
      </div>
    </div>
  );
}
