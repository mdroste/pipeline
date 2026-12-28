// The researcher's notes on a report's findings: how they are saved, read back
// and written out as Markdown. Findings and the header's Export share this, so
// a note typed a moment ago is in either export.
//
// A report can unmount while its final write is pending. Keep the latest
// unacknowledged snapshot and serialize writes across successive table mounts.
import type { Issue } from "../../lib/issues";
import { useEffect, useState } from "react";
import {
  forgetReportDraft,
  observeDecisions,
  recoverReportDraft,
  reportDraft,
  retainReportDraft,
  type DecisionBase,
} from "../../lib/reportDraftRecovery";
import { inForce, notOffered } from "../../lib/reading";
import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import type { EditChoice, EditSet } from "../../lib/reviewTypes";
import {
  evidenceCitation,
  type ArtifactLabels,
} from "../report-viewer/evidenceLabel";

export type Verdict = "accept" | "reject" | "done" | "";
export interface Annotation {
  status: Verdict;
  note: string;
  /** The version chosen for an accepted edit that offers several. */
  version?: string;
  /** The author's own wording for an accepted edit. */
  text?: string;
  /** The project's LaTeX that `text` was written from. */
  source?: string;
  /** What they wrote and haven't used, whatever they decided. It decides
   *  nothing: only the edit's own card reads it. */
  draft?: Draft;
}
/** The author's own wording, with the LaTeX it was written from, if any. */
export interface Draft {
  text: string;
  source?: string;
}
export type Annotations = Record<string, Annotation>;

/** A decision saved by an earlier version, which had Accept, Reject and
 *  Done controls. Unknown values are not shown. */
export function previousDecision(
  annotation: Annotation | undefined,
): string | null {
  switch (annotation?.status) {
    case "accept":
      return "Accepted";
    case "reject":
      return "Rejected";
    case "done":
      return "Done";
    default:
      return null;
  }
}

/** Refresh an open consumer on edits and discards, never on a save of the
 *  revision already on screen. */
export function useDecisionRevision(runId?: string | null) {
  const [revision, setRevision] = useState(0);
  useEffect(() => {
    if (!runId) return;
    return observeDecisions((changed) => {
      if (runId === changed) setRevision((n) => n + 1);
    });
  }, [runId]);
  return revision;
}

const decisionWrites = new Map<
  string,
  { value: Annotations; request: Promise<void> }
>();

export function enqueueSave(
  runId: string,
  value: Annotations,
  base: DecisionBase,
) {
  const previous = decisionWrites.get(runId);
  if (previous?.value === value) return previous.request;
  const content = JSON.stringify(value);
  const request = (previous?.request ?? Promise.resolve())
    .catch(() => undefined)
    .then(async () => {
      await reviewHistoryClient.saveAnnotations({
        runId,
        content,
        baseline: base.text,
      });
      // Advance only this reader's base, after the previous write completed.
      base.text = content;
    });
  decisionWrites.set(runId, { value, request });
  void request.then(
    () => {
      if (decisionWrites.get(runId)?.request === request)
        decisionWrites.delete(runId);
      if (reportDraft(runId)?.value === value) forgetReportDraft(runId);
      else retainReportDraft(runId);
    },
    () => {
      if (decisionWrites.get(runId)?.request === request)
        decisionWrites.delete(runId);
      retainReportDraft(runId);
    },
  );
  return request;
}

/** Reopening the editor can wait for the previous editor's final write so
 *  successful saves aren't mistaken for recovered failures. Export and Apply
 *  always read the current revision immediately. */
export async function openNotes(runId: string) {
  const writing = decisionWrites.get(runId);
  if (writing) await writing.request.catch(() => undefined);
  return readNotes(runId);
}

/** Read the live revision without waiting for an older write. */
export async function readNotes(runId: string): Promise<{
  text: string;
  recovered: boolean;
  base?: DecisionBase;
  value?: Annotations;
}> {
  const draft = reportDraft(runId) ?? recoverReportDraft(runId);
  if (draft)
    return {
      text: JSON.stringify(draft.value),
      recovered: true,
      base: draft.base,
      value: draft.value as Annotations,
    };
  const text = await reviewHistoryClient.annotations({ runId });
  if (reportDraft(runId)) return readNotes(runId);
  return { text, recovered: false };
}

/** Parse saved notes; a file that is not a JSON object is an error. */
export function parseNotes(text: string): Annotations {
  const loaded = JSON.parse(text) as Annotations;
  if (!loaded || typeof loaded !== "object" || Array.isArray(loaded)) {
    throw new Error("The notes file is not in the expected format.");
  }
  return loaded;
}

/** A report's accepted edits with the text chosen for each, and the undecided
 *  ones that suggest something, a moment-old decision included. Only decisions
 *  still in force count. */
export async function editDecisions(runId: string, set: EditSet) {
  const saved = parseNotes((await readNotes(runId)).text);
  const settled = notOffered(set, saved);
  const notes = inForce(set, saved);
  const having = (status: Verdict) =>
    set.edits.flatMap((edit): EditChoice[] => {
      const note = notes[edit.id];
      if ((note?.status ?? "") !== status) return [];
      if (!status && settled.has(edit.id)) return [];
      // Only an accepted edit has a version or wording to use.
      const { version, text, source } = (status === "accept" && note) || {};
      if (edit.versions?.length === 0 && !text) return [];
      return [
        {
          edit: edit.id,
          ...(version ? { version } : {}),
          ...(text ? { text } : {}),
          ...(source ? { source } : {}),
        },
      ];
    });
  return { accepted: having("accept"), undecided: having("") };
}

/** A finding as Markdown, for Copy: title, severity, text and evidence. */
export function findingMarkdown(issue: Issue, labels?: ArtifactLabels): string {
  const evidence = issue.evidence?.length
    ? `\n\n**Evidence:** ${issue.evidence.map((item) => evidenceCitation(item, labels)).join("; ")}`
    : "";
  return `## ${issue.title}${issue.severity ? ` _(${issue.severity})_` : ""}\n\n${issue.body}${evidence}`;
}

/** Both export routes include the whole report, even in a filtered list. */
export function findingsExportLabel(total: number): string {
  return total === 1
    ? "1 finding with notes"
    : `All ${total} findings with notes`;
}

/** Every finding in report order, numbered, with any earlier decision and
 *  the researcher's note. */
export function findingsMarkdown(
  ordered: readonly Issue[],
  annotations: Annotations,
  labels?: ArtifactLabels,
): string {
  return (
    "# Findings\n\n" +
    ordered
      .map((issue, n) => {
        const note = annotations[issue.id]?.note?.trim();
        const status = previousDecision(annotations[issue.id]);
        const evidence = issue.evidence?.length
          ? `\n\n**Evidence:** ${issue.evidence.map((item) => evidenceCitation(item, labels)).join("; ")}`
          : "";
        return `## ${n + 1}. ${issue.title}${issue.severity ? ` _(${issue.severity})_` : ""}\n\n${status ? `**Previous decision:** ${status}\n\n` : ""}${issue.body}${evidence}${note ? `\n\n> **Note:** ${note.replace(/\n/g, "\n> ")}` : ""}`;
      })
      .join("\n\n")
  );
}

/** The quotations a finding cites, each with its citation, for Copy. */
export function findingQuotes(issue: Issue, labels?: ArtifactLabels): string[] {
  return (issue.evidence ?? [])
    .filter((item) => item.quote)
    .map((item) => evidenceCitation(item, labels));
}
