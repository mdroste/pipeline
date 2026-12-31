// One finding of the ledger: a row of the report's Findings tab, which opens in
// place on its note, decision, combining and the reviews that reported it.
import { memo, useId, type KeyboardEvent, type MouseEvent } from "react";
import type { ArtifactSelectionTarget } from "../../lib/artifactTypes";
import {
  COLLECTION_STATE_LABELS,
  reportDecisionLabel,
} from "../../lib/findingState";
import { plural } from "../../lib/format";
import { keepsNativeMenu } from "../../lib/nativeContextMenu";
import type { ProjectIssue } from "../../lib/reviewCollectionTypes";
import type { RunSummary } from "../../lib/reviewTypes";
import { dateTimeLabel } from "../../lib/time";
import {
  Button,
  Field,
  SectionHeading,
  Select,
  Tag,
  TextField,
} from "../../ui";
import { Icon } from "../../ui/icons";
import { InlineMathText } from "../report-viewer/CompactMarkdown";
import SeverityLabel from "../report-viewer/SeverityLabel";
import { plainLabel } from "../research-panel/format";
import {
  evidenceTarget,
  occurrenceLabel,
  sourceLabel,
  STATUS_CHOICES,
} from "./presentation";
import "../report-workspace/findings.css";
import "./issueLedger.css";

interface IssueRowProps {
  issue: ProjectIssue;
  isExpanded: boolean;
  /** The unsaved note, when there is one. */
  noteDraft: string | undefined;
  noteReadOnly: boolean;
  mergeTarget: string | undefined;
  /** A status, note or merge request is in flight. */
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

/** Memoized so a note keystroke re-renders only its own row and Combine list:
 *  each prop is this row's data or a callback that keeps its identity. */
export const IssueRow = memo(function IssueRow({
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
}: IssueRowProps) {
  const titleId = useId();
  const detailId = useId();
  const note = noteDraft ?? issue.note;
  const decisionValue = issue.decision_updated ? issue.status : "automatic";
  // Combined findings can come from the same review.
  const reviews = new Set(issue.occurrences.map(({ run_id }) => run_id)).size;
  return (
    <article
      aria-labelledby={titleId}
      onContextMenu={onContextMenu(issue)}
      onKeyDown={(event) => {
        // The note field keeps the platform's own menu key.
        if (!keepsNativeMenu(event.target, null)) onMenuKey(issue, event);
      }}
      className="finding-row"
    >
      <div
        className="finding-row-line"
        onClick={(event) => {
          // The whole row answers a click; the title button handles its own.
          if (!(event.target as Element).closest("button")) onToggle(issue.id);
        }}
      >
        <span className="finding-row-severity">
          <SeverityLabel severity={issue.severity.toLowerCase()} />
        </span>
        <button
          type="button"
          aria-expanded={isExpanded}
          aria-controls={isExpanded ? detailId : undefined}
          onClick={() => onToggle(issue.id)}
          className="finding-row-toggle"
        >
          <span className="flex items-start gap-1.5">
            <span id={titleId} className="finding-row-title min-w-0 flex-1">
              <InlineMathText text={issue.title} />
            </span>
            <Icon
              size="sm"
              name="chevron-down"
              className={`mt-1 shrink-0 text-ink-muted transition-transform ${isExpanded ? "rotate-180" : ""}`}
            />
          </span>
          <span className="finding-row-meta">
            {issue.section && (
              <>
                <InlineMathText text={issue.section} /> ·{" "}
              </>
            )}
            {plural(reviews, "review")}
            {issue.status !== "open" && (
              <>
                {" · "}
                <span
                  className={
                    issue.status === "regressed" ? "text-warning" : undefined
                  }
                >
                  {COLLECTION_STATE_LABELS[issue.status]}
                </span>
              </>
            )}
          </span>
        </button>
      </div>

      {isExpanded && (
        <div id={detailId} className="finding-row-detail space-y-4">
          <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_15rem]">
            <div>
              <TextField
                multiline
                id={`project-issue-note-${issue.id}`}
                label="Note"
                aria-label={`Note for ${issue.title}`}
                readOnly={noteReadOnly}
                value={note}
                onChange={(event) => onNoteChange(issue.id, event.target.value)}
                rows={3}
                inputClassName="resize-y"
              />
              <Button
                size="sm"
                className="mt-2"
                disabled={pending || note === issue.note}
                onClick={() => onUpdate(issue, decisionValue, note)}
              >
                Save note
              </Button>
            </div>
            <div className="space-y-3">
              <Field
                label="Decision"
                help={
                  issue.decision_updated
                    ? `Changed ${dateTimeLabel(issue.decision_updated)}`
                    : undefined
                }
              >
                {(field) => (
                  <Select
                    id={field.id}
                    describedBy={field.describedBy}
                    label={`Decision for ${issue.title}`}
                    className="w-full"
                    value={decisionValue}
                    disabled={pending}
                    onChange={(value) => onUpdate(issue, value, note)}
                    options={STATUS_CHOICES.map(([value, label]) => ({
                      value,
                      label,
                    }))}
                  />
                )}
              </Field>
              {allIssues && allIssues.length > 1 && (
                <div>
                  <Field
                    label="Combine duplicate into"
                    id={`merge-${issue.id}`}
                  >
                    {(field) => (
                      <Select
                        id={field.id}
                        labelledBy={field.labelId}
                        className="w-full"
                        placeholder="Choose a finding…"
                        value={mergeTarget ?? ""}
                        onChange={(value) =>
                          onMergeTargetChange(issue.id, value)
                        }
                        options={allIssues
                          .filter((candidate) => candidate.id !== issue.id)
                          .map((candidate) => ({
                            value: candidate.id,
                            label: candidate.title,
                          }))}
                      />
                    )}
                  </Field>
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

          <div>
            <SectionHeading level={3} look="label">
              In these reviews
            </SectionHeading>
            <ul className="mt-2">
              {[...issue.occurrences].reverse().map((occurrence) => {
                const label = occurrenceLabel(
                  occurrence,
                  runsById.get(occurrence.run_id),
                );
                return (
                  <li
                    key={occurrence.key}
                    className="border-t border-line py-3 text-ui-meta text-ink-muted"
                  >
                    <div className="flex flex-wrap items-start gap-2">
                      <div className="min-w-0 flex-1">
                        <p
                          title={label}
                          className="truncate font-medium text-ink"
                        >
                          {label}
                        </p>
                        <p className="mt-0.5">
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
                      <p className="mt-2 whitespace-pre-wrap leading-5">
                        {occurrence.body}
                      </p>
                    )}
                    {occurrence.annotation_status && (
                      <p className="mt-2">
                        Decision in the report:{" "}
                        {reportDecisionLabel(occurrence.annotation_status) ??
                          plainLabel(occurrence.annotation_status)}
                        {occurrence.annotation_note &&
                          ` · ${occurrence.annotation_note}`}
                      </p>
                    )}
                    {occurrence.evidence.length > 0 && (
                      <div className="mt-2 flex flex-wrap items-center gap-1.5">
                        {occurrence.evidence.map((evidence, index) => {
                          const target = evidenceTarget(evidence);
                          const source = sourceLabel(evidence, index);
                          return target ? (
                            <Button
                              key={`${source}-${index}`}
                              size="sm"
                              aria-label={`Open ${source} from ${label}`}
                              onClick={() =>
                                onOpenRun(occurrence.run_id, target)
                              }
                            >
                              {source}
                            </Button>
                          ) : (
                            <Tag
                              key={`${source}-${index}`}
                              title={evidence.description || evidence.quote}
                            >
                              {source}
                            </Tag>
                          );
                        })}
                      </div>
                    )}
                  </li>
                );
              })}
            </ul>
          </div>
        </div>
      )}
    </article>
  );
});
