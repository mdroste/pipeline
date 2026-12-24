// The researcher's notes on a report's findings: how they are saved, read back
// and written out as Markdown. Findings and the header's Export share this, so
// a note typed a moment ago is in either export.
//
// A report can unmount while its final write is pending. Keep the latest
// unacknowledged snapshot and serialize writes across successive table mounts.
import type { Issue } from "../../lib/issues";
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

export interface DecisionBase {
  text: string;
}
export const pendingDecisions = new Map<
  string,
  { content: string; base: DecisionBase }
>();
export const decisionWrites = new Map<string, Promise<void>>();

export function enqueueSave(
  runId: string,
  value: Annotations,
  base: DecisionBase,
) {
  const content = JSON.stringify(value);
  const draft = { content, base };
  pendingDecisions.set(runId, draft);
  const previous = decisionWrites.get(runId) ?? Promise.resolve();
  const request = previous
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
  decisionWrites.set(runId, request);
  void request.then(
    () => {
      if (decisionWrites.get(runId) === request) {
        decisionWrites.delete(runId);
        if (pendingDecisions.get(runId) === draft)
          pendingDecisions.delete(runId);
      }
    },
    () => {
      if (decisionWrites.get(runId) === request) decisionWrites.delete(runId);
    },
  );
  return request;
}

/** The saved notes, or the newest unsaved ones this window still holds. */
export async function readNotes(runId: string): Promise<{
  text: string;
  recovered: boolean;
  base?: DecisionBase;
}> {
  const writing = decisionWrites.get(runId);
  if (writing) await writing.catch(() => undefined);
  const draft = pendingDecisions.get(runId);
  return draft === undefined
    ? {
        text: await reviewHistoryClient.annotations({ runId }),
        recovered: false,
      }
    : { text: draft.content, recovered: true, base: draft.base };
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
