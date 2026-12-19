import type {
  LlmRequestDetails,
  LogEntry,
  TokenTotals,
  SessionResponse,
} from "./reviewRuntimeTypes";
import { preparationLabel } from "./stageLabels";

// Compact token count: 1_234_567 → "1.2M", 45_678 → "45.7k", 832 → "832".
export function fmtTokens(n: number): string {
  if (n >= 1_000_000)
    return (n / 1_000_000).toFixed(1).replace(/\.0$/, "") + "M";
  if (n >= 1_000) return (n / 1_000).toFixed(1).replace(/\.0$/, "") + "k";
  return String(n);
}

export function isError(entry: LogEntry): boolean {
  return entry.level === "error" || entry.line.startsWith("ERROR");
}

export function isWarn(entry: LogEntry): boolean {
  return entry.level === "warn" || entry.line.startsWith("WARNING");
}

// Console line color: trust the backend `level` when meaningful, fall back to
// prefix-sniffing for orchestration lines that carry no level.
export function logLineClass(entry: LogEntry): string {
  if (isError(entry)) return "text-red-600 dark:text-red-400";
  if (isWarn(entry)) return "text-amber-600 dark:text-yellow-400";
  if (entry.level === "stderr" || entry.line.startsWith("[stderr]"))
    return "text-orange-600 dark:text-orange-400";
  if (entry.line.startsWith("Still waiting"))
    return "text-amber-700 dark:text-yellow-500";
  if (
    entry.level === "stdout" ||
    entry.line.startsWith("$") ||
    entry.line.startsWith("Wrote")
  )
    return "text-ink-muted";
  return "text-ink";
}

export function fmtClock(ms: number): string {
  const d = new Date(ms);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
}

export function fmtCount(n: number): string {
  return n.toLocaleString();
}

export function freshInputTokens(usage: TokenTotals): number {
  return Math.max(0, usage.input - usage.cached - usage.cacheWrite);
}

export function hasTokenUsage(usage: TokenTotals): boolean {
  return usage.input + usage.output > 0;
}

export function usageDescription(usage: TokenTotals): string {
  const fresh = freshInputTokens(usage);
  return [
    `Token usage: ${fmtCount(usage.input)} logical input tokens equals ${fmtCount(fresh)} fresh input tokens plus ${fmtCount(usage.cached)} cache-read tokens plus ${fmtCount(usage.cacheWrite)} cache-write tokens; ${fmtCount(usage.output)} output tokens.`,
    "Cache reads and cache writes are subsets of logical input, not additional tokens.",
    "Fresh input equals logical input minus cache reads minus cache writes.",
    "For an API-equivalent dollar estimate, price fresh input, cache reads, cache writes, and output at their separate list rates; cache reads are discounted, not free.",
    "The completed report's summary calculates this estimate for recognized models.",
    "Only providers that report usage are included.",
  ]
    .filter(Boolean)
    .join(" ");
}

export function fmtDuration(secs: number): string {
  if (secs >= 3600 && secs % 3600 === 0) return `${secs / 3600} h`;
  if (secs >= 60 && secs % 60 === 0) return `${secs / 60} min`;
  return `${fmtCount(secs)} s`;
}

export function capitalize(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

// Backend session labels read "Step: Technical [Section 2 · Codex]" or
// "Merge: Technical". The picker drops the "Step:" boilerplate, flattens the
// bracketed unit, and names the agent only when the label does not already.
export function sessionName(
  label: string,
  request?: LlmRequestDetails,
): string {
  const merge = /^Merge:\s*/.test(label);
  let name = preparationLabel(label.replace(/^(Step|Merge):\s*/, "")).replace(
    /\s*\[([^\]]+)\]/g,
    " · $1",
  );
  if (merge) name = `Merge · ${name}`;
  if (request) {
    const lower = name.toLowerCase();
    const named = [request.provider, request.provider_label].some((value) =>
      lower.includes(value.toLowerCase()),
    );
    if (!named) name += ` · ${capitalize(request.provider)}`;
  }
  return name;
}

export function requestText(request: LlmRequestDetails): string {
  const parts: string[] = [];
  if (request.system_prompt) {
    parts.push(
      `SYSTEM PROMPT${request.system_prompt_truncated ? " (PREVIEW TRUNCATED)" : ""}` +
        `\n\n${request.system_prompt}`,
    );
  }
  if (request.shared_context) {
    parts.push(
      `SHARED CONTEXT${request.shared_context_truncated ? " (PREVIEW TRUNCATED)" : ""}` +
        `\n\n${request.shared_context}`,
    );
  }
  parts.push(
    `TASK PROMPT${request.prompt_truncated ? " (PREVIEW TRUNCATED)" : ""}` +
      `\n\n${request.prompt}`,
  );
  return parts.join("\n\n" + "=".repeat(72) + "\n\n");
}

export type LogLevelFilter = "all" | "warn" | "error";

/** The short name of the call that wrote a line, or "" for run-wide lines. */
export function lineLabel(entry: LogEntry): string {
  return entry.label ? sessionName(entry.label) : "";
}

/**
 * Whether the lines come from more than one call. Only then does each line
 * need its call's name: a single step's own lines would just repeat it.
 */
export function mixesCalls(logs: LogEntry[]): boolean {
  let first: string | null = null;
  for (const e of logs) {
    if (!e.label) continue;
    if (first === null) first = e.label;
    else if (e.label !== first) return true;
  }
  return false;
}

/** A line as a log view shows it, with its call's name when `labelled`. */
export function displayLine(entry: LogEntry, labelled: boolean): string {
  const name = labelled ? lineLabel(entry) : "";
  return name ? `${name} · ${entry.line}` : entry.line;
}

/**
 * The lines a log view shows for one session, level and search. Streaming
 * response snapshots are left out: they are previews for the step view, and
 * the call's finished response still appears as a line.
 */
export function filterLogs(
  logs: LogEntry[],
  session: number | "master",
  level: LogLevelFilter,
  search: string,
): LogEntry[] {
  const needle = search.trim().toLowerCase();
  return logs.filter((e) => {
    if (e.response?.state === "streaming") return false;
    if (session !== "master" && e.session !== session) return false;
    if (level === "error" && !isError(e)) return false;
    if (level === "warn" && !isError(e) && !isWarn(e)) return false;
    if (
      needle &&
      !e.line.toLowerCase().includes(needle) &&
      !(session === "master" && lineLabel(e).toLowerCase().includes(needle))
    )
      return false;
    return true;
  });
}

/**
 * Log lines as text for the clipboard, named by call as the view shows them.
 * A view decides `labelled` from all its lines, so a search that narrows them
 * to one call still names it.
 */
export function logText(
  logs: LogEntry[],
  timestamps: boolean,
  labelled = mixesCalls(logs),
): string {
  return logs
    .map((e) => {
      const text = displayLine(e, labelled);
      return timestamps ? `[${fmtClock(e.t)}] ${text}` : text;
    })
    .join("\n");
}

const RUN_LOG_LINE = /^\[(\d{2}):(\d{2}):(\d{2})\] \[([a-z]+)\]/;
const DAY_MS = 86_400_000;

/**
 * The end of a bracketed tag that opens `text`, or -1. Session labels can hold
 * brackets of their own, as in "Step: Technical [Section 2 · Codex]".
 */
function closingBracket(text: string): number {
  let depth = 0;
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "[") depth++;
    else if (text[i] === "]" && --depth === 0) return i;
  }
  return -1;
}

/**
 * Read a saved `logs/run.log`. Each line is written as
 * `[HH:MM:SS] [level] [session:label] text`, the tag being `[session]` or
 * absent (pipeline/logging.rs, `write_to_sink`). A line that does not start
 * that way continues the line before it. Times are local clock times on
 * `day`, moving to the next day when the clock wraps past midnight.
 */
export function parseRunLog(text: string, day: Date = new Date()): LogEntry[] {
  const midnight = new Date(day);
  midnight.setHours(0, 0, 0, 0);
  const base = midnight.getTime();
  const entries: LogEntry[] = [];
  let dayOffset = 0;
  let lastSeconds = -1;
  const lines = text.split(/\r?\n/);
  if (lines[lines.length - 1] === "") lines.pop();
  for (const raw of lines) {
    const head = RUN_LOG_LINE.exec(raw);
    if (!head) {
      const previous = entries[entries.length - 1];
      if (previous) previous.line += `\n${raw}`;
      else
        entries.push({
          line: raw,
          session: null,
          label: null,
          level: "info",
          t: base,
        });
      continue;
    }
    const seconds = +head[1] * 3600 + +head[2] * 60 + +head[3];
    // Lines are written in order, so a clock that runs back by more than
    // half a day has passed midnight.
    if (lastSeconds >= 0 && seconds + 43_200 < lastSeconds) dayOffset++;
    lastSeconds = seconds;
    let rest = raw.slice(head[0].length);
    let session: number | null = null;
    let label: string | null = null;
    if (rest.startsWith(" [")) {
      const end = closingBracket(rest.slice(1));
      const tag = end > 0 ? rest.slice(2, end + 1) : "";
      const match = /^(\d+)(?::([\s\S]*))?$/.exec(tag);
      if (match) {
        session = Number(match[1]);
        label = match[2] ?? null;
        rest = rest.slice(end + 2);
      }
    }
    entries.push({
      line: rest.startsWith(" ") ? rest.slice(1) : rest,
      session,
      label,
      level: head[4],
      t: base + dayOffset * DAY_MS + seconds * 1000,
    });
  }
  return entries;
}

export function summarizeLogs(logs: LogEntry[]) {
  const map = new Map<
    number,
    {
      id: number;
      label: string;
      count: number;
      hasError: boolean;
      request?: LlmRequestDetails;
      response?: SessionResponse;
    }
  >();
  let errors = 0;
  for (const e of logs) {
    if (isError(e)) errors++;
    if (e.session == null) continue;
    let s = map.get(e.session);
    if (!s) {
      s = {
        id: e.session,
        label: e.label || `Model call ${e.session}`,
        count: 0,
        hasError: false,
      };
      map.set(e.session, s);
    }
    s.count++;
    if (s.label.startsWith("Session ") && e.label) s.label = e.label;
    if (isError(e)) s.hasError = true;
    if (e.request) s.request = e.request;
    if (e.response) s.response = e.response;
  }
  return {
    sessions: Array.from(map.values()).sort((a, b) => a.id - b.id),
    errorCount: errors,
  };
}
