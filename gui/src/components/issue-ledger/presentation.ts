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
import type { RunSummary } from "../../lib/reviewTypes";
import { dateLabel, dateTimeLabel } from "../../lib/time";
import type { TagTone } from "../../ui";

export const STATUS_ORDER: Record<ProjectIssueStatus, number> = {
  regressed: 0,
  open: 1,
  addressed: 2,
  dismissed: 3,
};

export const STATUS_TONES: Record<ProjectIssueStatus, TagTone> = {
  open: "running",
  addressed: "ok",
  dismissed: "neutral",
  regressed: "attention",
};

export const STATUS_LABELS: Record<ProjectIssueStatus, string> = {
  open: "Open",
  addressed: "Addressed",
  dismissed: "Dismissed",
  regressed: "Regressed",
};

export function occurrenceLabel(
  occurrence: ProjectIssueOccurrence,
  run?: RunSummary,
): string {
  return (
    run?.title || run?.input_name || occurrence.input_name || "Saved report"
  );
}

export function sourceLabel(evidence: ProjectIssueEvidence): string {
  const lines = evidence.line_start
    ? `:${evidence.line_start}${evidence.line_end && evidence.line_end !== evidence.line_start ? `–${evidence.line_end}` : ""}`
    : "";
  if (evidence.page) return `Page ${evidence.page}`;
  if (evidence.artifact_path) return `${evidence.artifact_path}${lines}`;
  if (evidence.source_path) return `${evidence.source_path}${lines}`;
  if (evidence.source_hash) return `Source ${evidence.source_hash}`;
  if (evidence.description) return `${evidence.description}${lines}`;
  if (lines) return `Line ${lines.slice(1)}`;
  if (evidence.asset_id) return `Asset ${evidence.asset_id}`;
  if (evidence.node_id) return `Node ${evidence.node_id}`;
  return "Evidence";
}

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

export function exportEvidence(evidence: ProjectIssueEvidence): string {
  const references = [
    evidence.page ? `p. ${evidence.page}` : "",
    evidence.line_start
      ? `line ${evidence.line_start}${evidence.line_end && evidence.line_end !== evidence.line_start ? `–${evidence.line_end}` : ""}`
      : "",
    evidence.node_id ? `node ${evidence.node_id}` : "",
    evidence.asset_id ? `asset ${evidence.asset_id}` : "",
    evidence.artifact_path ? `artifact ${evidence.artifact_path}` : "",
    evidence.source_path ? `source ${evidence.source_path}` : "",
    evidence.source_hash ? `source hash ${evidence.source_hash}` : "",
  ].filter(Boolean);
  const location = references.join(", ") || evidence.description || "source";
  const description =
    evidence.description && evidence.description !== location
      ? ` — ${evidence.description}`
      : "";
  return `${location}${description}${evidence.quote ? ` (“${evidence.quote}”)` : ""}`;
}

/** A finding as Markdown, for Copy: its latest observation and evidence. */
export function issueMarkdown(issue: ProjectIssue): string {
  const latest = issue.occurrences[issue.occurrences.length - 1];
  const evidence = latest?.evidence.length
    ? `\n\n**Evidence:** ${latest.evidence.map(exportEvidence).join("; ")}`
    : "";
  return `## ${issue.title}${issue.severity ? ` _(${issue.severity})_` : ""}\n\n**Status:** ${issue.status}${latest?.body ? `\n\n${latest.body}` : ""}${evidence}${issue.note ? `\n\n**Collection note:** ${issue.note}` : ""}`;
}

export const LIFECYCLE = [
  ["automatic", "Follow report annotations"],
  ["open", "Open"],
  ["addressed", "Addressed"],
  ["dismissed", "Dismissed"],
  ["regressed", "Regressed"],
] as const;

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
      return `## ${issueIndex + 1}. ${issue.title}\n\n- Status: ${issue.status}\n- Severity: ${issue.severity || "unspecified"}\n- First observed: ${dateLabel(issueFirstObserved(issue))}\n- Last observed: ${dateLabel(issueLastObserved(issue))}\n- Occurrences: ${issue.occurrences.length}${issue.section ? `\n- Current section/location: ${issue.section}` : ""}${issue.note ? `\n\n**Collection note:** ${issue.note}` : ""}\n\n### Observations\n\n${occurrences}`;
    })
    .join("\n\n");
  return `# ${project.name} — Findings across reviews\n\nExported ${dateTimeLabel(new Date())}. Lifecycle decisions are collection-level; observations retain their original report provenance.\n\n${body || "No findings match the current filters."}\n`;
}
