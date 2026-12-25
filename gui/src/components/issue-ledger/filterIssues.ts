import { severityRank } from "../../lib/issues";
import type { ProjectIssue } from "../../lib/reviewCollectionTypes";
import { issueLastObserved, STATUS_ORDER } from "./presentation";

/** What the ledger is narrowed to. "all" leaves a filter open. */
export interface LedgerFilters {
  search: string;
  status: string;
  severity: string;
  /** A workflow's profile id. */
  workflow: string;
  /** A run id. */
  run: string;
}

/** The findings that match, by status, then severity, then newest observation. */
export function filterIssues(
  issues: ProjectIssue[],
  filters: LedgerFilters,
): ProjectIssue[] {
  const query = filters.search.trim().toLowerCase();
  return issues
    .filter(
      (issue) => filters.status === "all" || issue.status === filters.status,
    )
    .filter(
      (issue) =>
        filters.severity === "all" || issue.severity === filters.severity,
    )
    .filter(
      (issue) =>
        filters.workflow === "all" ||
        issue.occurrences.some(
          (occurrence) => occurrence.profile_id === filters.workflow,
        ),
    )
    .filter(
      (issue) =>
        filters.run === "all" ||
        issue.occurrences.some(
          (occurrence) => occurrence.run_id === filters.run,
        ),
    )
    .filter(
      (issue) =>
        !query ||
        [
          issue.title,
          issue.section,
          issue.note,
          ...issue.occurrences.flatMap((occurrence) => [
            occurrence.body,
            occurrence.step_label,
            occurrence.profile_name,
            occurrence.input_name,
          ]),
        ].some((value) => value.toLowerCase().includes(query)),
    )
    .sort(
      (left, right) =>
        STATUS_ORDER[left.status] - STATUS_ORDER[right.status] ||
        severityRank(left.severity.toLowerCase()) -
          severityRank(right.severity.toLowerCase()) ||
        issueLastObserved(right).localeCompare(issueLastObserved(left)),
    );
}
