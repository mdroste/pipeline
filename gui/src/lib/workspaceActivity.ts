/**
 * What the assistant did while answering, in plain words.
 *
 * Conversation runtimes save each step beside the messages as a transcript
 * item and send the same item in `itemStarted` and `itemCompleted` events.
 * ChatGPT steps keep the shape the host stored; API and Claude Code steps are
 * Pipeline's own `toolCall` records. This module is the only frontend reader
 * of those step payloads. It reads small display fields, ignores reasoning,
 * and leaves out kinds it does not know rather than misdescribing them.
 */
import { fromResearcher, isMessage, payloadText } from "./workspaceTranscript";
import type {
  ConversationTurn,
  TranscriptItem,
} from "./workbench/sessionTypes";

export type WorkCategory =
  "read" | "command" | "edit" | "search" | "page" | "tool";
export type WorkState = "running" | "done" | "failed" | "declined";

export interface WorkStep {
  key: string;
  category: WorkCategory;
  /** Past tense for the finished list: "Read", "Ran", "Edited". */
  verb: string;
  /** Present tense for the live line: "Reading analysis/main.do". */
  live: string;
  /** What the step acted on, shortened for display. */
  detail: string | null;
  /** The full path or address behind a shortened detail. */
  title?: string;
  /** The detail is a command, shown in monospace. */
  code: boolean;
  /** The file read or changed, for counting distinct files. */
  path: string | null;
  durationMs: number | null;
  state: WorkState;
}

export interface TurnWork {
  turnId: string;
  /** At most MAX_LISTED_STEPS, in order. */
  steps: WorkStep[];
  /** Steps counted but left out of the list. */
  hidden: number;
  counts: Record<WorkCategory, number>;
  durationMs: number | null;
  /** The message the summary belongs to. */
  anchorId: string;
  /** Shown after the anchor (a response with no answer) instead of inside it. */
  after: boolean;
}

/** One turn can take hundreds of steps; the list stays readable and cheap. */
export const MAX_LISTED_STEPS = 100;

type Payload = Record<string, unknown>;

const text = (value: unknown) =>
  typeof value === "string" && value.trim() ? value.trim() : null;
const record = (value: unknown): Payload | null =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Payload)
    : null;

function state(payload: Payload): WorkState {
  if (payload.status === "inProgress") return "running";
  if (payload.status === "failed" || payload.success === false) return "failed";
  if (payload.status === "declined") return "declined";
  return "done";
}

/** Paths under the project read as project paths; others keep their end. */
export function displayPath(path: string, roots: readonly string[]) {
  for (const root of roots) {
    const base = root.replace(/[\\/]+$/, "");
    if (base && (path.startsWith(`${base}/`) || path.startsWith(`${base}\\`)))
      return path.slice(base.length + 1);
  }
  if (!/^([a-zA-Z]:)?[\\/]/.test(path)) return path;
  const parts = path.split(/[\\/]+/).filter(Boolean);
  return parts.length > 3 ? `…/${parts.slice(-3).join("/")}` : path;
}

/** `bash -lc '…'` and similar wrappers add nothing a researcher needs. */
export function shownCommand(command: string) {
  const wrapped = command.match(
    /^(?:\S*\/)?(?:ba|z)?sh\s+-l?c\s+(['"])([\s\S]*)\1\s*$/,
  );
  return (wrapped ? wrapped[2] : command).trim();
}

/** Tool arguments arrive as an object or as JSON text that may be cut short. */
function argumentsOf(value: unknown): Payload {
  const object = record(value);
  if (object) return object;
  if (typeof value !== "string") return {};
  try {
    return record(JSON.parse(value)) ?? {};
  } catch {
    const found: Payload = {};
    for (const key of ["path", "command", "query", "url", "page"]) {
      const match = value.match(
        new RegExp(`"${key}"\\s*:\\s*"((?:[^"\\\\]|\\\\.)*)"`),
      );
      if (match) found[key] = match[1].replace(/\\(.)/g, "$1");
    }
    return found;
  }
}

interface StepBase {
  key: string;
  durationMs: number | null;
  state: WorkState;
  roots: readonly string[];
}

function fileStep(
  base: StepBase,
  category: "read" | "edit",
  verb: string,
  live: string,
  rawPath: string | null,
): WorkStep {
  const detail = rawPath ? displayPath(rawPath, base.roots) : null;
  return {
    key: base.key,
    category,
    verb,
    live: detail ? `${live} ${detail}` : `${live} a file`,
    detail: detail ?? "a file",
    title: rawPath && detail !== rawPath ? rawPath : undefined,
    code: false,
    path: rawPath,
    durationMs: base.durationMs,
    state: base.state,
  };
}

function plainStep(
  base: StepBase,
  category: WorkCategory,
  verb: string,
  live: string,
  detail: string | null,
  code = false,
): WorkStep {
  return {
    key: base.key,
    category,
    verb,
    live,
    detail,
    code,
    path: null,
    durationMs: base.durationMs,
    state: base.state,
  };
}

const commandStep = (base: StepBase, command: string | null) =>
  plainStep(
    base,
    "command",
    "Ran",
    "Running a command",
    command ? shownCommand(command) : "a command",
    Boolean(command),
  );

const PROPOSALS: Record<string, string> = {
  workbench_note_propose: "a note",
  workbench_claim_propose: "a claim",
  workbench_evidence_propose: "an evidence link",
  workbench_source_propose: "a source",
  workbench_task_propose: "an automation",
};
const RECORD_READS = new Set([
  "workbench_research_records",
  "workbench_research_object_v1",
  "workbench_project_context",
  "workbench_anchor_read",
  "workbench_task_catalog",
]);

/** Pipeline's host tools, by the name every runtime gives them. */
function toolStep(base: StepBase, rawName: string, args: Payload): WorkStep {
  const name = rawName.replace(/^mcp__.+?__/, "");
  const query = text(args.query);
  switch (name) {
    case "Bash":
    case "shell":
      return commandStep(base, text(args.command));
    case "WebSearch":
    case "web_search":
      return plainStep(
        base,
        "search",
        "Searched the web for",
        "Searching the web",
        query,
      );
    case "WebFetch":
    case "web_fetch":
      return plainStep(
        base,
        "page",
        "Opened",
        "Reading a web page",
        text(args.url),
      );
    case "web_download":
      return fileStep(
        base,
        "edit",
        "Downloaded",
        "Downloading",
        text(args.path),
      );
    case "project_read":
      return fileStep(base, "read", "Read", "Reading", text(args.path));
    case "project_edit":
      return fileStep(base, "edit", "Edited", "Editing", text(args.path));
    case "project_create":
      return fileStep(base, "edit", "Created", "Creating", text(args.path));
    case "project_files":
      return plainStep(
        base,
        "tool",
        "Listed",
        "Listing project files",
        "project files",
      );
    case "writing_samples":
    case "writing_sample_read":
      return plainStep(
        base,
        "tool",
        "Read",
        "Reading your writing samples",
        "your writing samples",
      );
    case "workbench_paper_read":
      return plainStep(base, "tool", "Read", "Reading the paper", "the paper");
    case "workbench_paper_page": {
      const page =
        typeof args.page === "number" || text(args.page)
          ? String(args.page)
          : null;
      const detail = page ? `page ${page} of the paper` : "a page of the paper";
      return plainStep(base, "tool", "Viewed", `Reading ${detail}`, detail);
    }
    case "workbench_paper_search":
      return plainStep(
        base,
        "tool",
        "Searched the paper for",
        "Searching the paper",
        query,
      );
    case "workbench_source_read":
      return plainStep(base, "tool", "Read", "Reading a source", "a source");
    case "workbench_research_search_v1":
      return plainStep(
        base,
        "tool",
        "Searched project records for",
        "Searching project records",
        query,
      );
    case "workbench_recall_search":
      return plainStep(
        base,
        "tool",
        "Looked back for",
        "Looking back through the project",
        query,
      );
    case "workbench_recall_read":
      return plainStep(
        base,
        "tool",
        "Read",
        "Reading earlier work",
        "earlier work",
      );
    case "workbench_dataset_rows_v1":
      return plainStep(base, "tool", "Read", "Reading data rows", "data rows");
    case "workbench_research_run":
      return plainStep(
        base,
        "command",
        "Ran",
        "Running an analysis",
        "an analysis",
      );
    case "workbench_run_lookup":
      return plainStep(
        base,
        "tool",
        "Read",
        "Reading analysis output",
        "analysis output",
      );
  }
  if (PROPOSALS[name])
    return plainStep(
      base,
      "tool",
      "Proposed",
      `Proposing ${PROPOSALS[name]}`,
      PROPOSALS[name],
    );
  if (RECORD_READS.has(name))
    return plainStep(
      base,
      "tool",
      "Read",
      "Reading project records",
      "project records",
    );
  return plainStep(
    base,
    "tool",
    "Used",
    "Using a tool",
    name.replace(/_/g, " ") || "a tool",
  );
}

/**
 * The steps one transcript item records. Most items are one step; a ChatGPT
 * file change lists each file, and a command that only read files lists them.
 */
export function workSteps(
  itemKind: string,
  value: unknown,
  roots: readonly string[] = [],
): WorkStep[] {
  const payload = record(value);
  if (!payload) return [];
  const id = text(payload.id) ?? itemKind;
  const durationMs =
    typeof payload.durationMs === "number" ? payload.durationMs : null;
  const base: StepBase = { key: id, durationMs, state: state(payload), roots };
  switch (itemKind) {
    case "commandExecution": {
      const actions = Array.isArray(payload.commandActions)
        ? payload.commandActions.map(record)
        : [];
      const cwd = text(payload.cwd);
      const reads =
        actions.length > 0 &&
        actions.every((action) => action?.type === "read" && text(action.path));
      if (!reads) return [commandStep(base, text(payload.command))];
      const within = cwd ? [...roots, cwd] : roots;
      return actions.map((action, index) =>
        fileStep(
          {
            ...base,
            key: `${id}:${index}`,
            durationMs: actions.length === 1 ? durationMs : null,
            roots: within,
          },
          "read",
          "Read",
          "Reading",
          text(action!.path),
        ),
      );
    }
    case "fileChange": {
      const changes = Array.isArray(payload.changes) ? payload.changes : [];
      return changes.flatMap((change, index) => {
        const entry = record(change);
        if (!entry) return [];
        const kind = record(entry.kind)?.type;
        const [verb, live] =
          kind === "add"
            ? ["Created", "Creating"]
            : kind === "delete"
              ? ["Deleted", "Deleting"]
              : ["Edited", "Editing"];
        return [
          fileStep(
            { ...base, key: `${id}:${index}` },
            "edit",
            verb,
            live,
            text(entry.path),
          ),
        ];
      });
    }
    case "webSearch": {
      const action = record(payload.action);
      if (action?.type === "openPage" || action?.type === "findInPage")
        return [
          plainStep(
            base,
            "page",
            "Opened",
            "Reading a web page",
            text(action.url),
          ),
        ];
      return [
        plainStep(
          base,
          "search",
          "Searched the web for",
          "Searching the web",
          text(payload.query),
        ),
      ];
    }
    case "imageView":
      return [fileStep(base, "read", "Viewed", "Viewing", text(payload.path))];
    case "mcpToolCall":
    case "dynamicToolCall":
      return [
        toolStep(
          base,
          text(payload.tool) ?? "",
          argumentsOf(payload.arguments),
        ),
      ];
    case "toolCall":
      return [
        toolStep(base, text(payload.tool) ?? "", argumentsOf(payload.input)),
      ];
    default:
      return [];
  }
}

/** The live line for an item that just started, or null for none. */
export function liveLabel(
  itemKind: string,
  value: unknown,
  roots: readonly string[] = [],
): string | null {
  const steps = workSteps(itemKind, value, roots);
  if (steps.length <= 1) return steps[0]?.live ?? null;
  const first = steps[0];
  if (steps.every((step) => step.category === first.category)) {
    if (first.category === "read") return `Reading ${steps.length} files`;
    if (first.category === "edit") return `Editing ${steps.length} files`;
  }
  return first.live;
}

/** "8s", "1m 12s", "2m", "1h 4m". */
export function workDuration(ms: number): string {
  const seconds = Math.max(1, Math.round(ms / 1000));
  if (seconds < 60) return `${seconds}s`;
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) {
    const rest = seconds % 60;
    return rest ? `${minutes}m ${rest}s` : `${minutes}m`;
  }
  const rest = minutes % 60;
  return rest
    ? `${Math.floor(minutes / 60)}h ${rest}m`
    : `${Math.floor(minutes / 60)}h`;
}

const plural = (count: number, one: string, many = `${one}s`) =>
  `${count} ${count === 1 ? one : many}`;

/** "Worked for 1m 12s · read 3 files · ran 1 command · edited 2 files". */
export function workSummary(work: TurnWork): string {
  const { counts } = work;
  const parts = [
    counts.read && `read ${plural(counts.read, "file")}`,
    counts.command && `ran ${plural(counts.command, "command")}`,
    counts.edit && `edited ${plural(counts.edit, "file")}`,
    counts.search &&
      (counts.search === 1
        ? "searched the web"
        : `searched the web ${counts.search} times`),
    counts.page && `opened ${plural(counts.page, "web page")}`,
    counts.tool && `used ${plural(counts.tool, "tool")}`,
  ].filter((part): part is string => Boolean(part));
  if (work.durationMs !== null)
    parts.unshift(`Worked for ${workDuration(work.durationMs)}`);
  const line = parts.join(" · ");
  return line.charAt(0).toUpperCase() + line.slice(1);
}

function countSteps(steps: readonly WorkStep[]) {
  const counts: Record<WorkCategory, number> = {
    read: 0,
    command: 0,
    edit: 0,
    search: 0,
    page: 0,
    tool: 0,
  };
  const files = { read: new Set<string>(), edit: new Set<string>() };
  for (const step of steps) {
    if ((step.category === "read" || step.category === "edit") && step.path) {
      if (files[step.category].has(step.path)) continue;
      files[step.category].add(step.path);
    }
    counts[step.category] += 1;
  }
  return counts;
}

function elapsed(turn: ConversationTurn): number | null {
  if (!turn.terminalAt) return null;
  const ms = Date.parse(turn.terminalAt) - Date.parse(turn.createdAt);
  return Number.isFinite(ms) && ms >= 0 ? ms : null;
}

/**
 * The work behind each finished response, by turn. `complete` says the items
 * reach the conversation's start; otherwise a turn whose opening message is
 * not loaded is left out, so a partly loaded response is never undercounted.
 */
export function turnWork(
  items: readonly TranscriptItem[],
  turns: readonly ConversationTurn[],
  complete: boolean,
  roots: readonly string[] = [],
): Map<string, TurnWork> {
  const finished = new Map(
    turns.filter((turn) => turn.terminalAt).map((turn) => [turn.id, turn]),
  );
  const collected = new Map<
    string,
    { steps: WorkStep[]; asked: string | null; answer: string | null }
  >();
  for (const item of items) {
    if (!item.turnId || !finished.has(item.turnId)) continue;
    let entry = collected.get(item.turnId);
    if (!entry) {
      entry = { steps: [], asked: null, answer: null };
      collected.set(item.turnId, entry);
    }
    if (isMessage(item)) {
      if (fromResearcher(item)) entry.asked = item.id;
      else if (payloadText(item)) entry.answer = item.id;
    } else entry.steps.push(...workSteps(item.itemKind, item.payload, roots));
  }
  const work = new Map<string, TurnWork>();
  for (const [turnId, entry] of collected) {
    const anchorId = entry.answer ?? entry.asked;
    if (!entry.steps.length || !anchorId || (!complete && !entry.asked))
      continue;
    work.set(turnId, {
      turnId,
      steps: entry.steps.slice(0, MAX_LISTED_STEPS),
      hidden: Math.max(0, entry.steps.length - MAX_LISTED_STEPS),
      counts: countSteps(entry.steps),
      durationMs: elapsed(finished.get(turnId)!),
      anchorId,
      after: !entry.answer,
    });
  }
  return work;
}

/** The same work keyed by the message it is shown with. */
export function workByMessage(
  work: ReadonlyMap<string, TurnWork>,
): Map<string, TurnWork> {
  return new Map([...work.values()].map((entry) => [entry.anchorId, entry]));
}
