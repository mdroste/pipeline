// One finding of the ledger: its decision, note, evidence and combining.
import { memo, type KeyboardEvent, type MouseEvent } from "react";
import type { ArtifactSelectionTarget } from "../../lib/artifactTypes";
import { keepsNativeMenu } from "../../lib/nativeContextMenu";
import type { ProjectIssue } from "../../lib/reviewCollectionTypes";
import type { RunSummary } from "../../lib/reviewTypes";
import { dateLabel, dateTimeLabel } from "../../lib/time";
import { Button, Select, Tag } from "../../ui";
import { plainLabel } from "../research-panel/format";
import {
  evidenceTarget,
  issueFirstObserved,
  issueLastObserved,
  LIFECYCLE,
  occurrenceLabel,
  sourceLabel,
  STATUS_LABELS,
  STATUS_TONES,
} from "./presentation";

interface IssueCardProps {
  issue: ProjectIssue;
  isExpanded: boolean;
  /** The unsaved note, when there is one. */
  noteDraft: string | undefined;
  noteReadOnly: boolean;
  mergeTarget: string | undefined;
  /** A lifecycle, note or merge request is in flight. */
  pending: boolean;
  /** Every finding in the ledger, for the Combine choices. */
  allIssues: ProjectIssue[] | undefined;
  runsById: Map<string, RunSummary>;
  onOpenRun: (runId: string, source?: ArtifactSelectionTarget) => void;
  onToggle: (issueId: string) => void;
  onNoteChange: (issueId: string, note: string) => void;
  onMergeTargetChange: (issueId: string, targetId: string) => void;
  onUpdate: (issue: ProjectIssue, status: string, note: string) => void;
  onMerge: (issue: ProjectIssue) => void;
  onContextMenu: (
    issue: ProjectIssue,
  ) => (event: MouseEvent<HTMLElement>) => void;
  onMenuKey: (
    issue: ProjectIssue,
    event: KeyboardEvent<HTMLElement>,
  ) => boolean;
}

/** One finding card. Memoized so a note keystroke re-renders only its own
 *  card and Combine list: each prop is this card's data or a callback that
 *  keeps its identity. */
export const IssueCard = memo(function IssueCard({
  issue,
  isExpanded,
  noteDraft,
  noteReadOnly,
  mergeTarget,
  pending,
  allIssues,
  runsById,
  onOpenRun,
  onToggle,
  onNoteChange,
  onMergeTargetChange,
  onUpdate,
  onMerge,
  onContextMenu,
  onMenuKey,
}: IssueCardProps) {
  const latest = issue.occurrences[issue.occurrences.length - 1];
  const decisionValue = issue.decision_updated ? issue.status : "automatic";
  return (
    <article
      onContextMenu={onContextMenu(issue)}
      onKeyDown={(event) => {
        // The note field keeps the platform's own menu key.
        if (!keepsNativeMenu(event.target, null)) onMenuKey(issue, event);
      }}
      className="overflow-hidden rounded-xl border border-line"
    >
      <button
        type="button"
        aria-label={`Review ${issue.title}`}
        aria-expanded={isExpanded}
        onClick={() => onToggle(issue.id)}
        className="flex w-full items-start gap-4 px-4 py-3 text-left hover:bg-sunken"
      >
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <Tag tone={STATUS_TONES[issue.status]}>
              {STATUS_LABELS[issue.status]}
            </Tag>
            {issue.severity && (
              <span className="text-ui-meta font-medium uppercase text-ink-muted">
                {issue.severity}
              </span>
            )}
            {issue.section && (
              <span className="truncate text-ui-meta text-ink-muted">
                {issue.section}
              </span>
            )}
          </div>
          <h3 className="mt-1.5 text-sm font-medium text-ink">{issue.title}</h3>
          <p className="mt-1 text-ui-meta text-ink-muted">
            {issue.occurrences.length} observation
            {issue.occurrences.length === 1 ? "" : "s"} · first{" "}
            {dateLabel(issueFirstObserved(issue))} · last{" "}
            {dateLabel(issueLastObserved(issue))}
            {latest ? ` · ${latest.profile_name}` : ""}
          </p>
        </div>
        <span className="mt-1 text-xs text-ink-muted">
          {isExpanded ? "Hide" : "Review"}
        </span>
      </button>

      {isExpanded && (
        <div className="border-t border-line bg-sunken px-4 py-4">
          <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_15rem]">
            <div>
              <label
                htmlFor={`project-issue-note-${issue.id}`}
                className="text-ui-label font-medium text-ink"
              >
                Collection note or decision rationale
              </label>
              <textarea
                id={`project-issue-note-${issue.id}`}
                readOnly={noteReadOnly}
                value={noteDraft ?? issue.note}
                onChange={(event) => onNoteChange(issue.id, event.target.value)}
                rows={3}
                className="mt-1 w-full resize-y rounded-lg border border-line-control bg-surface px-3 py-2 text-ui-label"
                placeholder="This note persists across future reports."
              />
              <Button
                size="sm"
                className="mt-2"
                disabled={pending || (noteDraft ?? issue.note) === issue.note}
                onClick={() =>
                  onUpdate(issue, decisionValue, noteDraft ?? issue.note)
                }
              >
                Save note
              </Button>
            </div>
            <div className="space-y-3">
              <div>
                <p className="text-ui-label font-medium text-ink">Lifecycle</p>
                <Select
                  label={`Lifecycle for ${issue.title}`}
                  className="mt-1 w-full"
                  value={decisionValue}
                  disabled={pending}
                  onChange={(value) =>
                    onUpdate(issue, value, noteDraft ?? issue.note)
                  }
                  options={LIFECYCLE.map(([value, label]) => ({
                    value,
                    label,
                  }))}
                />
              </div>
              <p className="text-ui-meta leading-4 text-ink-muted">
                {issue.decision_updated
                  ? `Collection decision updated ${dateTimeLabel(issue.decision_updated)}.`
                  : "Uses earlier report decisions when available."}
              </p>
              {allIssues && allIssues.length > 1 && (
                <div>
                  <p
                    id={`merge-${issue.id}-label`}
                    className="text-ui-label font-medium text-ink"
                  >
                    Combine duplicate into
                  </p>
                  <Select
                    id={`merge-${issue.id}`}
                    labelledBy={`merge-${issue.id}-label`}
                    className="mt-1 w-full"
                    placeholder="Choose a finding…"
                    value={mergeTarget ?? ""}
                    onChange={(value) => onMergeTargetChange(issue.id, value)}
                    options={allIssues
                      .filter((candidate) => candidate.id !== issue.id)
                      .map((candidate) => ({
                        value: candidate.id,
                        label: candidate.title,
                      }))}
                  />
                  <Button
                    size="sm"
                    className="mt-2"
                    disabled={!mergeTarget || pending}
                    onClick={() => onMerge(issue)}
                  >
                    Combine
                  </Button>
                </div>
              )}
            </div>
          </div>

          <div className="mt-5 space-y-3">
            <h4 className="ui-section-label">Report observations</h4>
            {[...issue.occurrences].reverse().map((occurrence) => {
              const run = runsById.get(occurrence.run_id);
              return (
                <div
                  key={occurrence.key}
                  className="rounded-lg border border-line bg-surface p-3"
                >
                  <div className="flex flex-wrap items-start gap-2">
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-xs font-medium text-ink">
                        {occurrenceLabel(occurrence, run)}
                      </p>
                      <p className="mt-0.5 text-ui-meta text-ink-muted">
                        {dateTimeLabel(occurrence.observed_at)} ·{" "}
                        {occurrence.profile_name} · {occurrence.step_label}
                        {occurrence.section ? ` · ${occurrence.section}` : ""}
                      </p>
                    </div>
                    <Button
                      size="sm"
                      onClick={() => onOpenRun(occurrence.run_id)}
                    >
                      Open report
                    </Button>
                  </div>
                  {occurrence.body && (
                    <p className="mt-2 whitespace-pre-wrap text-xs leading-5 text-ink-muted">
                      {occurrence.body}
                    </p>
                  )}
                  {occurrence.annotation_status && (
                    <p className="mt-2 text-ui-meta text-ink-muted">
                      Report annotation:{" "}
                      {plainLabel(occurrence.annotation_status)}
                      {occurrence.annotation_note
                        ? ` — ${occurrence.annotation_note}`
                        : ""}
                    </p>
                  )}
                  {occurrence.evidence.length > 0 && (
                    <div className="mt-2 flex flex-wrap gap-1.5">
                      {occurrence.evidence.map((evidence, index) => {
                        const target = evidenceTarget(evidence);
                        const label = sourceLabel(evidence);
                        return target ? (
                          <Button
                            key={`${label}-${index}`}
                            size="sm"
                            aria-label={`Open ${label} from ${occurrenceLabel(occurrence, run)}`}
                            onClick={() => onOpenRun(occurrence.run_id, target)}
                          >
                            {label}
                          </Button>
                        ) : (
                          <span
                            key={`${label}-${index}`}
                            title={evidence.description || evidence.quote}
                            className="rounded-md bg-sunken px-2 py-1 text-ui-meta text-ink-muted"
                          >
                            {label}
                          </span>
                        );
                      })}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </div>
      )}
    </article>
  );
});
