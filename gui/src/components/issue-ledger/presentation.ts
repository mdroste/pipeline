// How a finding tracked across reviews reads: its labels, where its evidence
// is, and its Markdown when it is copied or exported.
import type { ArtifactSelectionTarget } from "../../lib/artifactTypes";
import type {
  Project,
  ProjectIssue,
  ProjectIssueEvidence,
  ProjectIssueOccurrence,
  ProjectIssueStatus,
} from "../../lib/reviewCollectionTypes";
import { COLLECTION_STATE_LABELS } from "../../lib/findingState";
import type { IssueEvidence } from "../../lib/issues";
import type { RunSummary } from "../../lib/reviewTypes";
import { dateLabel, dateTimeLabel } from "../../lib/time";
import {
  evidenceCitation,
  evidenceLabel,
} from "../report-viewer/evidenceLabel";

export const STATUS_ORDER: Record<ProjectIssueStatus, number> = {
  regressed: 0,
  open: 1,
  addressed: 2,
  dismissed: 3,
};

export function occurrenceLabel(
  occurrence: ProjectIssueOccurrence,
  run?: RunSummary,
): string {
  return (
    run?.title || run?.input_name || occurrence.input_name || "Saved report"
  );
}

/** Evidence in the form a report's own findings use. */
const reportEvidence = (evidence: ProjectIssueEvidence): IssueEvidence => ({
  page: evidence.page,
  lineStart: evidence.line_start,
  lineEnd: evidence.line_end,
  artifactPath: evidence.artifact_path,
  sourcePath: evidence.source_path,
  description: evidence.description,
  quote: evidence.quote,
});

/** The name of a piece of evidence, by the report's rule: its page, file and
 *  lines, or what it is, and never an internal id. */
export const sourceLabel = (evidence: ProjectIssueEvidence, index: number) =>
  evidenceLabel(reportEvidence(evidence), index);

export function evidenceTarget(
  evidence: ProjectIssueEvidence,
): ArtifactSelectionTarget | undefined {
  if (!evidence.page && !evidence.artifact_path) return undefined;
  return { page: evidence.page, relPath: evidence.artifact_path };
}

export function issueFirstObserved(issue: ProjectIssue): string {
  return issue.occurrences[0]?.observed_at || issue.created;
}

export function issueLastObserved(issue: ProjectIssue): string {
  return (
    issue.occurrences[issue.occurrences.length - 1]?.observed_at ||
    issue.updated
  );
}

/** A piece of evidence in copied or exported text, as a report cites it. */
export const exportEvidence = (evidence: ProjectIssueEvidence): string =>
  evidenceCitation(reportEvidence(evidence));

/** A finding as Markdown, for Copy: its latest report and evidence. */
export function issueMarkdown(issue: ProjectIssue): string {
  const latest = issue.occurrences[issue.occurrences.length - 1];
  const evidence = latest?.evidence.length
    ? `\n\n**Evidence:** ${latest.evidence.map(exportEvidence).join("; ")}`
    : "";
  return `## ${issue.title}${issue.severity ? ` _(${issue.severity})_` : ""}\n\n**Status:** ${COLLECTION_STATE_LABELS[issue.status]}${latest?.body ? `\n\n${latest.body}` : ""}${evidence}${issue.note ? `\n\n**Collection note:** ${issue.note}` : ""}`;
}

/** The decisions for a finding. The first leaves its status to the decisions
 *  made in the reports. */
export const STATUS_CHOICES: ["automatic" | ProjectIssueStatus, string][] = [
  ["automatic", "Follow the reports"],
  ["open", COLLECTION_STATE_LABELS.open],
  ["addressed", COLLECTION_STATE_LABELS.addressed],
  ["dismissed", COLLECTION_STATE_LABELS.dismissed],
  ["regressed", COLLECTION_STATE_LABELS.regressed],
];

export function exportLedger(project: Project, issues: ProjectIssue[]): string {
  const body = issues
    .map((issue, issueIndex) => {
      const occurrences = issue.occurrences
        .map((occurrence) => {
          const evidence = occurrence.evidence.length
            ? `\n  - Evidence: ${occurrence.evidence.map(exportEvidence).join("; ")}`
            : "";
          const section = occurrence.section ? ` · ${occurrence.section}` : "";
          return `- ${dateLabel(occurrence.observed_at)} · ${occurrence.input_name} · ${occurrence.profile_name}${section}\n  - ${occurrence.body.replaceAll("\n", " ")}${evidence}`;
        })
        .join("\n");
      return `## ${issueIndex + 1}. ${issue.title}\n\n- Status: ${COLLECTION_STATE_LABELS[issue.status]}\n- Severity: ${issue.severity || "unspecified"}\n- First observed: ${dateLabel(issueFirstObserved(issue))}\n- Last observed: ${dateLabel(issueLastObserved(issue))}\n- Occurrences: ${issue.occurrences.length}${issue.section ? `\n- Current section/location: ${issue.section}` : ""}${issue.note ? `\n\n**Collection note:** ${issue.note}` : ""}\n\n### In these reviews\n\n${occurrences}`;
    })
    .join("\n\n");
  return `# ${project.name} — Findings across reviews\n\nExported ${dateTimeLabel(new Date())}. Each status is this collection’s own. Reports keep their own decisions.\n\n${body || "No findings match the current filters."}\n`;
}
