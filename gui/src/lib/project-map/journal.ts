// The project's journal: what happened, day by day, read from Git and
// Pipeline's own records. Nothing here is typed in for the journal; it lists
// commits, runs, captured versions, proposed edits, decisions and
// conversations as they already are.

import type { OverviewAction } from "../project-overview/types";
import type { ResearchExecution } from "../workbench/executionTypes";
import type { ResearchNote } from "../workbench/researchTypes";
import { dayName, listed } from "./catchup";
import { fileName } from "./derive";
import type { HistoryCommit, ProjectMap } from "./types";

export type JournalFilter =
  "all" | "writing" | "analysis" | "decisions" | "coauthors";
export const JOURNAL_FILTERS: { id: JournalFilter; label: string }[] = [
  { id: "all", label: "All" },
  { id: "writing", label: "Writing" },
  { id: "analysis", label: "Analysis" },
  { id: "decisions", label: "Decisions" },
  { id: "coauthors", label: "Coauthors" },
];

export type JournalKind =
  "commit" | "run" | "version" | "edit" | "decision" | "conversation";
export interface JournalEntry {
  id: string;
  kind: JournalKind;
  at: number;
  /** "You", "Assistant", or a coauthor's name. */
  who: string;
  title: string;
  detail?: string;
  /** The filters, besides All, that show this entry. */
  tags: Exclude<JournalFilter, "all">[];
  attention?: boolean;
  action?: OverviewAction;
}
export interface JournalDay {
  key: string;
  label: string;
  entries: JournalEntry[];
}
export interface JournalInput {
  commits: HistoryCommit[];
  executions?: ResearchExecution[];
  notes?: ResearchNote[];
  versions?: { title: string; capturedAt: string; revisionId: string }[];
  edits?: {
    id: string;
    capturedAt: string;
    state: string;
    instruction: string;
  }[];
  sessions?: { id: string; title: string; updatedAt: string }[];
}

const WRITING = /\.(tex|bib|md|qmd|rmd|txt|docx?)$/i;
const ANALYSIS =
  /\.(do|ado|r|py|jl|m|sas|sh|ipynb|csv|tsv|dta|parquet|rds|rdata|xlsx?|sav|feather|json)$/i;
const SCRIPT = /\.(do|ado|r|py|jl|m|sas|sh|qmd|rmd|ipynb)$/i;

const clip = (text: string, length = 120) =>
  text.length > length ? `${text.slice(0, length - 1).trimEnd()}…` : text;
const time = (at: string | null | undefined) => {
  const ms = at ? Date.parse(at) : NaN;
  return Number.isFinite(ms) ? ms : null;
};

function filesDetail(paths: string[]): string {
  if (!paths.length) return "";
  const names = paths.slice(0, 3).map(fileName);
  return paths.length > 3
    ? `${names.join(", ")} and ${paths.length - 3} more`
    : listed(names);
}

const RUN_OUTCOME: Record<string, string> = {
  completed: "finished",
  failed: "failed",
  interrupted: "was interrupted",
  timed_out: "ran out of time",
  outcome_unknown: "ended without a clear result",
  running: "is running",
  queued: "is waiting to run",
};

/** Every entry, newest first. */
export function journalEntries(input: JournalInput): JournalEntry[] {
  const entries: JournalEntry[] = [];
  for (const commit of input.commits) {
    const at = time(commit.date);
    if (at === null) continue;
    const paths = commit.files.map((file) => file.path);
    const tags: JournalEntry["tags"] = [];
    if (paths.some((path) => WRITING.test(path))) tags.push("writing");
    if (paths.some((path) => ANALYSIS.test(path))) tags.push("analysis");
    if (!commit.mine) tags.push("coauthors");
    entries.push({
      id: `commit-${commit.sha}`,
      kind: "commit",
      at,
      who: commit.mine ? "You" : commit.author,
      title: commit.subject || "Commit without a message",
      detail: filesDetail(paths),
      tags,
      action: { kind: "tab", label: "Commits", tab: "version-control" },
    });
  }
  for (const run of input.executions ?? []) {
    const at = time(run.startedAt ?? run.createdAt);
    if (at === null) continue;
    const script = [...run.command].reverse().find((arg) => SCRIPT.test(arg));
    const name = script ? fileName(script) : run.command.join(" ");
    entries.push({
      id: `run-${run.id}`,
      kind: "run",
      at,
      who: run.sessionId ? "Assistant" : "You",
      title: `Ran ${clip(name, 60)}`,
      detail: `It ${RUN_OUTCOME[run.outcome] ?? run.outcome}.`,
      tags: ["analysis"],
      attention: ["failed", "interrupted", "timed_out"].includes(run.outcome),
      action: {
        kind: "tab",
        label: "Open run",
        tab: "execution",
        targetId: run.id,
      },
    });
  }
  for (const version of input.versions ?? []) {
    const at = time(version.capturedAt);
    if (at === null) continue;
    entries.push({
      id: `version-${version.revisionId}`,
      kind: "version",
      at,
      who: "You",
      title: `Captured a version of ${version.title}`,
      tags: ["writing"],
      action: {
        kind: "document",
        label: "Compare",
        revisionId: version.revisionId,
        mode: "compare",
      },
    });
  }
  for (const edit of input.edits ?? []) {
    const at = time(edit.capturedAt);
    if (at === null) continue;
    entries.push({
      id: `edit-${edit.id}`,
      kind: "edit",
      at,
      who: "Assistant",
      title: `Proposed an edit: ${clip(edit.instruction || "no instruction", 90)}`,
      detail: edit.state.replace(/_/g, " "),
      tags: [],
      action: {
        kind: "tab",
        label: "Review edit",
        tab: "edits",
        targetId: edit.id,
      },
    });
  }
  for (const note of input.notes ?? []) {
    if (note.kind !== "decision" || note.state === "rejected") continue;
    if (note.state === "proposed") continue;
    const at = time(note.updatedAt);
    if (at === null) continue;
    entries.push({
      id: `decision-${note.id}`,
      kind: "decision",
      at,
      who: "You",
      title:
        note.state === "retired"
          ? `Retired a decision: ${clip(note.body)}`
          : `Decided: ${clip(note.body)}`,
      tags: ["decisions"],
      action: { kind: "notes", label: "Open note", noteId: note.id },
    });
  }
  for (const session of input.sessions ?? []) {
    const at = time(session.updatedAt);
    if (at === null) continue;
    entries.push({
      id: `conversation-${session.id}`,
      kind: "conversation",
      at,
      who: "Assistant",
      title: `Conversation: ${clip(session.title, 90)}`,
      tags: [],
      action: { kind: "tab", label: "Open", tab: "conversations" },
    });
  }
  return entries.sort((a, b) => b.at - a.at);
}

function dayLabel(ms: number, now: number): string {
  const name = dayName(ms, now);
  if (name === "today" || name === "yesterday")
    return `${name[0].toUpperCase()}${name.slice(1)}`;
  const date = new Date(ms);
  return date.toLocaleDateString(undefined, {
    weekday: "long",
    month: "long",
    day: "numeric",
    ...(date.getFullYear() !== new Date(now).getFullYear()
      ? { year: "numeric" }
      : {}),
  });
}

/** The entries a filter and a search leave, grouped by day. */
export function journalDays(
  entries: JournalEntry[],
  filter: JournalFilter,
  query: string,
  now: number,
): JournalDay[] {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const days: JournalDay[] = [];
  for (const entry of entries) {
    if (filter !== "all" && !entry.tags.includes(filter)) continue;
    const text =
      `${entry.who} ${entry.title} ${entry.detail ?? ""}`.toLowerCase();
    if (!words.every((word) => text.includes(word))) continue;
    const date = new Date(entry.at);
    const key = `${date.getFullYear()}-${date.getMonth() + 1}-${date.getDate()}`;
    const day = days.at(-1);
    if (day?.key === key) day.entries.push(entry);
    else days.push({ key, label: dayLabel(entry.at, now), entries: [entry] });
  }
  return days;
}

export interface JournalDecision {
  id: string;
  body: string;
  retired: boolean;
  at: number;
}
export interface JournalOpen {
  id: string;
  text: string;
  /** Where a note left in the paper's text is. */
  location?: { path: string; line: number };
  noteId?: string;
}

/** The decisions kept, newest first, and those retired after them. */
export function journalDecisions(notes: ResearchNote[]): JournalDecision[] {
  return notes
    .filter(
      (note) =>
        note.kind === "decision" &&
        (note.state === "accepted" || note.state === "retired"),
    )
    .map((note) => ({
      id: note.id,
      body: note.body,
      retired: note.state === "retired",
      at: time(note.updatedAt) ?? 0,
    }))
    .sort((a, b) => Number(a.retired) - Number(b.retired) || b.at - a.at);
}

/** Questions still open, and the notes the paper's text leaves to do. */
export function journalOpen(
  notes: ResearchNote[],
  map: ProjectMap | null,
): JournalOpen[] {
  const questions: JournalOpen[] = notes
    .filter(
      (note) =>
        (note.kind === "question" || note.kind === "next_step") &&
        note.state === "accepted",
    )
    .map((note) => ({
      id: `note-${note.id}`,
      text: note.body,
      noteId: note.id,
    }));
  const markers: JournalOpen[] = (map?.markers ?? []).map((marker) => ({
    id: `marker-${marker.path}-${marker.line}`,
    text: marker.text || marker.kind,
    location: { path: marker.path, line: marker.line },
  }));
  return [...questions, ...markers];
}
