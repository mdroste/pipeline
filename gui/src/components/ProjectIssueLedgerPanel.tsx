import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import { reportExportClient } from "../lib/reportExportClient";
import { reviewCollectionClient } from "../lib/reviewCollectionClient";
import { confirmDialog } from "./DialogService";
import type {
  Project,
  ProjectIssue,
  ProjectIssueEvidence,
  ProjectIssueLedger,
  ProjectIssueOccurrence,
  ProjectIssueStatus,
} from "../lib/reviewCollectionTypes";
import type { RunSummary } from "../lib/reviewTypes";
import type { ArtifactSelectionTarget } from "../lib/artifactTypes";
import { keepsNativeMenu } from "../lib/nativeContextMenu";
import { ContextMenu, useContextMenu } from "../ui";
import FindingMenuItems, { type FindingMenuActions } from "./FindingMenuItems";
import ReportIssueLink from "./ReportIssueLink";
import FindingFilter from "./FindingFilter";

interface Props {
  onNotesChange?: (state: "clean" | "dirty" | "saving") => void;
  readOnly?: boolean;
  project: Project;
  runs: RunSummary[];
  onOpenRun: (runId: string, source?: ArtifactSelectionTarget) => void;
}

const STATUS_ORDER: Record<ProjectIssueStatus, number> = {
  regressed: 0,
  open: 1,
  addressed: 2,
  dismissed: 3,
};

const STATUS_STYLES: Record<ProjectIssueStatus, string> = {
  open: "ui-tone-running",
  addressed: "ui-tone-success",
  dismissed: "ui-tone-idle",
  regressed: "ui-tone-attention",
};

function formatDate(value: string, withTime = false): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString(
    undefined,
    withTime
      ? {
          year: "numeric",
          month: "short",
          day: "numeric",
          hour: "2-digit",
          minute: "2-digit",
        }
      : { year: "numeric", month: "short", day: "numeric" },
  );
}

function severityRank(value: string): number {
  switch (value.toLowerCase()) {
    case "high":
    case "critical":
    case "major":
      return 0;
    case "medium":
    case "moderate":
      return 1;
    case "low":
    case "minor":
      return 2;
    default:
      return 3;
  }
}

function occurrenceLabel(
  occurrence: ProjectIssueOccurrence,
  run?: RunSummary,
): string {
  return (
    run?.title || run?.input_name || occurrence.input_name || "Saved report"
  );
}

function sourceLabel(evidence: ProjectIssueEvidence): string {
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

function evidenceTarget(
  evidence: ProjectIssueEvidence,
): ArtifactSelectionTarget | undefined {
  if (!evidence.page && !evidence.artifact_path) return undefined;
  return { page: evidence.page, relPath: evidence.artifact_path };
}

function issueFirstObserved(issue: ProjectIssue): string {
  return issue.occurrences[0]?.observed_at || issue.created;
}

function issueLastObserved(issue: ProjectIssue): string {
  return (
    issue.occurrences[issue.occurrences.length - 1]?.observed_at ||
    issue.updated
  );
}

function exportEvidence(evidence: ProjectIssueEvidence): string {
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
function issueMarkdown(issue: ProjectIssue): string {
  const latest = issue.occurrences[issue.occurrences.length - 1];
  const evidence = latest?.evidence.length
    ? `\n\n**Evidence:** ${latest.evidence.map(exportEvidence).join("; ")}`
    : "";
  return `## ${issue.title}${issue.severity ? ` _(${issue.severity})_` : ""}\n\n**Status:** ${issue.status}${latest?.body ? `\n\n${latest.body}` : ""}${evidence}${issue.note ? `\n\n**Collection note:** ${issue.note}` : ""}`;
}

const LIFECYCLE = [
  ["automatic", "Follow report annotations"],
  ["open", "Open"],
  ["addressed", "Addressed"],
  ["dismissed", "Dismissed"],
  ["regressed", "Regressed"],
] as const;

function exportLedger(project: Project, issues: ProjectIssue[]): string {
  const body = issues
    .map((issue, issueIndex) => {
      const occurrences = issue.occurrences
        .map((occurrence) => {
          const evidence = occurrence.evidence.length
            ? `\n  - Evidence: ${occurrence.evidence.map(exportEvidence).join("; ")}`
            : "";
          const section = occurrence.section ? ` · ${occurrence.section}` : "";
          return `- ${formatDate(occurrence.observed_at)} · ${occurrence.input_name} · ${occurrence.profile_name}${section}\n  - ${occurrence.body.replaceAll("\n", " ")}${evidence}`;
        })
        .join("\n");
      return `## ${issueIndex + 1}. ${issue.title}\n\n- Status: ${issue.status}\n- Severity: ${issue.severity || "unspecified"}\n- First observed: ${formatDate(issueFirstObserved(issue))}\n- Last observed: ${formatDate(issueLastObserved(issue))}\n- Occurrences: ${issue.occurrences.length}${issue.section ? `\n- Current section/location: ${issue.section}` : ""}${issue.note ? `\n\n**Collection note:** ${issue.note}` : ""}\n\n### Observations\n\n${occurrences}`;
    })
    .join("\n\n");
  return `# ${project.name} — Findings across reviews\n\nExported ${formatDate(new Date().toISOString(), true)}. Lifecycle decisions are collection-level; observations retain their original report provenance.\n\n${body || "No findings match the current filters."}\n`;
}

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
  onOpenRun: Props["onOpenRun"];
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
const IssueCard = memo(function IssueCard({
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
      className="overflow-hidden rounded-xl border border-gray-200 dark:border-gray-800"
    >
      <button
        type="button"
        aria-label={`Review ${issue.title}`}
        aria-expanded={isExpanded}
        onClick={() => onToggle(issue.id)}
        className="flex w-full items-start gap-4 px-4 py-3 text-left hover:bg-gray-50 dark:hover:bg-gray-900/50"
      >
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span
              className={`rounded-full px-2 py-0.5 text-ui-meta font-semibold uppercase ${STATUS_STYLES[issue.status]}`}
            >
              {issue.status}
            </span>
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
          <h3 className="mt-1.5 text-sm font-medium text-gray-950 dark:text-gray-50">
            {issue.title}
          </h3>
          <p className="mt-1 text-ui-meta text-ink-muted">
            {issue.occurrences.length} observation
            {issue.occurrences.length === 1 ? "" : "s"} · first{" "}
            {formatDate(issueFirstObserved(issue))} · last{" "}
            {formatDate(issueLastObserved(issue))}
            {latest ? ` · ${latest.profile_name}` : ""}
          </p>
        </div>
        <span className="mt-1 text-xs text-gray-400">
          {isExpanded ? "Hide" : "Review"}
        </span>
      </button>

      {isExpanded && (
        <div className="border-t border-gray-200 bg-gray-50/60 px-4 py-4 dark:border-gray-800 dark:bg-gray-900/30">
          <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_15rem]">
            <div>
              <label
                htmlFor={`project-issue-note-${issue.id}`}
                className="text-ui-label font-medium text-gray-700 dark:text-gray-300"
              >
                Collection note or decision rationale
              </label>
              <textarea
                id={`project-issue-note-${issue.id}`}
                readOnly={noteReadOnly}
                value={noteDraft ?? issue.note}
                onChange={(event) => onNoteChange(issue.id, event.target.value)}
                rows={3}
                className="mt-1 w-full resize-y rounded-lg border border-gray-300 bg-white px-3 py-2 text-ui-label dark:border-gray-700 dark:bg-gray-950"
                placeholder="This note persists across future reports."
              />
              <button
                type="button"
                disabled={pending || (noteDraft ?? issue.note) === issue.note}
                onClick={() =>
                  onUpdate(issue, decisionValue, noteDraft ?? issue.note)
                }
                className="mt-2 rounded-lg border border-gray-300 px-3 py-1.5 text-ui-label disabled:opacity-40 dark:border-gray-700"
              >
                Save note
              </button>
            </div>
            <div className="space-y-3">
              <label className="block text-ui-label font-medium text-gray-700 dark:text-gray-300">
                Lifecycle
                <select
                  aria-label={`Lifecycle for ${issue.title}`}
                  value={decisionValue}
                  disabled={pending}
                  onChange={(event) =>
                    onUpdate(issue, event.target.value, noteDraft ?? issue.note)
                  }
                  className="mt-1 block w-full rounded-lg border border-gray-300 bg-white px-2 py-2 text-ui-label dark:border-gray-700 dark:bg-gray-950"
                >
                  {LIFECYCLE.map(([value, label]) => (
                    <option key={value} value={value}>
                      {label}
                    </option>
                  ))}
                </select>
              </label>
              <p className="text-ui-meta leading-4 text-ink-muted">
                {issue.decision_updated
                  ? `Collection decision updated ${formatDate(issue.decision_updated, true)}.`
                  : "Based on your accept, reject, and done choices in the reports."}
              </p>
              {allIssues && allIssues.length > 1 && (
                <div>
                  <label
                    className="text-ui-label font-medium text-gray-700 dark:text-gray-300"
                    htmlFor={`merge-${issue.id}`}
                  >
                    Combine duplicate into
                  </label>
                  <select
                    id={`merge-${issue.id}`}
                    value={mergeTarget ?? ""}
                    onChange={(event) =>
                      onMergeTargetChange(issue.id, event.target.value)
                    }
                    className="mt-1 block w-full rounded-lg border border-gray-300 bg-white px-2 py-2 text-ui-label dark:border-gray-700 dark:bg-gray-950"
                  >
                    <option value="">Choose issue…</option>
                    {allIssues
                      .filter((candidate) => candidate.id !== issue.id)
                      .map((candidate) => (
                        <option key={candidate.id} value={candidate.id}>
                          {candidate.title}
                        </option>
                      ))}
                  </select>
                  <button
                    type="button"
                    disabled={!mergeTarget || pending}
                    onClick={() => onMerge(issue)}
                    className="mt-2 rounded-lg border border-gray-300 px-3 py-1.5 text-ui-label disabled:opacity-40 dark:border-gray-700"
                  >
                    Combine
                  </button>
                </div>
              )}
            </div>
          </div>

          <div className="mt-5 space-y-3">
            <h4 className="text-ui-meta font-semibold uppercase tracking-wide text-ink-muted">
              Report observations
            </h4>
            {[...issue.occurrences].reverse().map((occurrence) => {
              const run = runsById.get(occurrence.run_id);
              return (
                <div
                  key={occurrence.key}
                  className="rounded-lg border border-gray-200 bg-white p-3 dark:border-gray-800 dark:bg-gray-950"
                >
                  <div className="flex flex-wrap items-start gap-2">
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-xs font-medium text-gray-900 dark:text-gray-100">
                        {occurrenceLabel(occurrence, run)}
                      </p>
                      <p className="mt-0.5 text-ui-meta text-ink-muted">
                        {formatDate(occurrence.observed_at, true)} ·{" "}
                        {occurrence.profile_name} · {occurrence.step_label}
                        {occurrence.section ? ` · ${occurrence.section}` : ""}
                      </p>
                    </div>
                    <button
                      type="button"
                      onClick={() => onOpenRun(occurrence.run_id)}
                      className="rounded-md border border-gray-300 px-2 py-1 text-ui-label dark:border-gray-700"
                    >
                      Open report
                    </button>
                  </div>
                  {occurrence.body && (
                    <p className="mt-2 whitespace-pre-wrap text-xs leading-5 text-gray-600 dark:text-gray-400">
                      {occurrence.body}
                    </p>
                  )}
                  {occurrence.annotation_status && (
                    <p className="mt-2 text-ui-meta text-ink-muted">
                      Report annotation: {occurrence.annotation_status}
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
                          <button
                            key={`${label}-${index}`}
                            type="button"
                            aria-label={`Open ${label} from ${occurrenceLabel(occurrence, run)}`}
                            onClick={() => onOpenRun(occurrence.run_id, target)}
                            className="rounded-md bg-gray-100 px-2 py-1 text-ui-label text-gray-700 hover:bg-gray-200 dark:bg-gray-800 dark:text-gray-300 dark:hover:bg-gray-700"
                          >
                            {label}
                          </button>
                        ) : (
                          <span
                            key={`${label}-${index}`}
                            title={evidence.description || evidence.quote}
                            className="rounded-md bg-gray-100 px-2 py-1 text-ui-meta text-gray-500 dark:bg-gray-800 dark:text-gray-400"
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

export default function ProjectIssueLedgerPanel({
  project,
  onNotesChange,
  readOnly,
  runs,
  onOpenRun,
}: Props) {
  const [ledger, setLedger] = useState<ProjectIssueLedger | null>(null);
  const [loading, setLoading] = useState(true);
  const [pendingIssueId, setPendingIssueId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [noteDrafts, setNoteDrafts] = useState<Record<string, string>>({});
  const [combining, setCombining] = useState(false);
  const dirtyNotes = ledger?.issues.some(
    ({ id, note }) => (noteDrafts[id] ?? note) !== note,
  );
  useLayoutEffect(() => {
    onNotesChange?.(
      pendingIssueId || combining ? "saving" : dirtyNotes ? "dirty" : "clean",
    );
  }, [pendingIssueId, combining, dirtyNotes, onNotesChange]);
  const [mergeTargets, setMergeTargets] = useState<Record<string, string>>({});
  const [search, setSearch] = useState("");
  const [statusFilter, setStatusFilter] = useState("all");
  const [severityFilter, setSeverityFilter] = useState("all");
  const [workflowFilter, setWorkflowFilter] = useState("all");
  const [runFilter, setRunFilter] = useState("all");
  // The ledger whose notes the drafts were seeded from.
  const ledgerRef = useRef<ProjectIssueLedger | null>(null);
  // Only the latest refresh may install its ledger or report its outcome.
  const refreshRef = useRef(0);
  // Bumped when the collection or its reports change, so lifecycle, note
  // and merge responses for the previous scope are discarded.
  const scopeRef = useRef(0);

  const installLedger = (next: ProjectIssueLedger) => {
    const previousNotes = new Map(
      ledgerRef.current?.issues.map((issue) => [issue.id, issue.note]) ?? [],
    );
    ledgerRef.current = next;
    setLedger(next);
    // A draft is an unsaved edit only while it differs from the note it
    // was seeded from; otherwise show the note the backend now holds.
    setNoteDrafts((current) =>
      Object.fromEntries(
        next.issues.map((issue) => {
          const draft = current[issue.id];
          return [
            issue.id,
            draft !== undefined && draft !== previousNotes.get(issue.id)
              ? draft
              : issue.note,
          ];
        }),
      ),
    );
  };

  /** Forget drafts so the next ledger shows the stored notes. With `sent`,
   *  keep a draft the user changed after it was sent. */
  const dropDrafts = (issueIds: string[], sent?: string) =>
    setNoteDrafts((current) => {
      const next = { ...current };
      issueIds.forEach((issueId) => {
        if (sent === undefined || next[issueId] === sent) delete next[issueId];
      });
      return next;
    });

  const refresh = async () => {
    const request = ++refreshRef.current;
    const isCurrent = () => request === refreshRef.current;
    setLoading(true);
    setError(null);
    try {
      const next = await reviewCollectionClient.syncLedger({
        projectId: project.id,
      });
      if (isCurrent()) installLedger(next);
    } catch (caught) {
      if (isCurrent())
        setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      if (isCurrent()) setLoading(false);
    }
  };

  // A different collection starts clean.
  useEffect(() => {
    ledgerRef.current = null;
    setLedger(null);
    setExpanded(new Set());
    setNoteDrafts({});
    setMergeTargets({});
    setSearch("");
    setStatusFilter("all");
    setSeverityFilter("all");
    setWorkflowFilter("all");
    setRunFilter("all");
  }, [project.id]);

  // Adding or removing a report only refreshes the ledger: installLedger keeps
  // unsaved note drafts, and expanded rows and filters stay as they were.
  const runIdsKey = project.run_ids.join("\0");
  useEffect(() => {
    const members = runIdsKey.split("\0");
    setRunFilter((current) =>
      current === "all" || members.includes(current) ? current : "all",
    );
    void refresh();
    return () => {
      refreshRef.current += 1;
      scopeRef.current += 1;
    };
  }, [project.id, runIdsKey]);

  const runsById = useMemo(
    () => new Map(runs.map((run) => [run.run_id, run])),
    [runs],
  );
  const workflows = useMemo(() => {
    const values = new Map<string, string>();
    ledger?.issues.forEach((issue) =>
      issue.occurrences.forEach((occurrence) => {
        values.set(
          occurrence.profile_id,
          occurrence.profile_name || occurrence.profile_id,
        );
      }),
    );
    return [...values].sort((left, right) => left[1].localeCompare(right[1]));
  }, [ledger]);
  const severities = useMemo(
    () =>
      [
        ...new Set(
          ledger?.issues.map((issue) => issue.severity).filter(Boolean) ?? [],
        ),
      ].sort(
        (left, right) =>
          severityRank(left) - severityRank(right) || left.localeCompare(right),
      ),
    [ledger],
  );

  const visibleIssues = useMemo(() => {
    const query = search.trim().toLowerCase();
    return (ledger?.issues ?? [])
      .filter(
        (issue) => statusFilter === "all" || issue.status === statusFilter,
      )
      .filter(
        (issue) =>
          severityFilter === "all" || issue.severity === severityFilter,
      )
      .filter(
        (issue) =>
          workflowFilter === "all" ||
          issue.occurrences.some(
            (occurrence) => occurrence.profile_id === workflowFilter,
          ),
      )
      .filter(
        (issue) =>
          runFilter === "all" ||
          issue.occurrences.some(
            (occurrence) => occurrence.run_id === runFilter,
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
          severityRank(left.severity) - severityRank(right.severity) ||
          issueLastObserved(right).localeCompare(issueLastObserved(left)),
      );
  }, [ledger, runFilter, search, severityFilter, statusFilter, workflowFilter]);

  const counts = useMemo(() => {
    const values: Record<ProjectIssueStatus, number> = {
      open: 0,
      addressed: 0,
      dismissed: 0,
      regressed: 0,
    };
    ledger?.issues.forEach((issue) => {
      values[issue.status] += 1;
    });
    return values;
  }, [ledger]);

  const updateIssue = async (
    issue: ProjectIssue,
    status: string,
    note: string,
  ) => {
    if (pendingIssueId) return;
    const scope = scopeRef.current;
    setPendingIssueId(issue.id);
    setError(null);
    try {
      const updated = await reviewCollectionClient.updateIssue({
        projectId: project.id,
        issueId: issue.id,
        status,
        note,
      });
      if (scope !== scopeRef.current) return;
      // The saved note may differ from the draft (the backend trims it).
      dropDrafts([issue.id], note);
      installLedger(updated);
    } catch (caught) {
      if (scope === scopeRef.current)
        setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setPendingIssueId(null);
    }
  };

  const mergeIssue = async (issue: ProjectIssue) => {
    const targetIssueId = mergeTargets[issue.id];
    if (!targetIssueId || pendingIssueId) return;
    const scope = scopeRef.current;
    const target = ledger?.issues.find((i) => i.id === targetIssueId);
    if (!target) return;
    if (
      [issue, target].some(({ id, note }) => (noteDrafts[id] ?? note) !== note)
    ) {
      setError("Save the notes on both findings before combining them.");
      return;
    }
    // Neither note can change between confirmation and the merged response.
    setCombining(true);
    try {
      const confirmed = await confirmDialog(
        `“${issue.title}” will be removed and its report observations moved to “${target?.title ?? "the chosen finding"}”. This can't be undone.`,
        {
          title: "Combine these findings?",
          confirmLabel: "Combine",
          destructive: true,
        },
      );
      if (!confirmed || scope !== scopeRef.current) return;
      setPendingIssueId(issue.id);
      setError(null);
      const merged = await reviewCollectionClient.mergeIssues({
        projectId: project.id,
        sourceIssueId: issue.id,
        targetIssueId,
      });
      if (scope !== scopeRef.current) return;
      // The merge rewrites the target's note; show it rather than the
      // target's pre-merge draft.
      dropDrafts([issue.id, targetIssueId]);
      installLedger(merged);
      setExpanded((current) => {
        const next = new Set(current);
        next.delete(issue.id);
        next.add(targetIssueId);
        return next;
      });
    } catch (caught) {
      if (scope === scopeRef.current)
        setError(caught instanceof Error ? caught.message : String(caught));
    } finally {
      setCombining(false);
      setPendingIssueId(null);
    }
  };

  const exportVisible = async () => {
    setError(null);
    try {
      const suggestedName = `${
        project.name
          .replace(/[^a-z0-9]+/gi, "-")
          .replace(/^-|-$/g, "")
          .toLowerCase() || "project"
      }-findings.md`;
      // The backend runs the native save dialog and writes only to the
      // user-chosen path; the webview never supplies a filesystem path.
      await reportExportClient.saveText({
        content: exportLedger(project, visibleIssues),
        suggestedName,
      });
    } catch (caught) {
      setError(
        `Finding export failed: ${caught instanceof Error ? caught.message : String(caught)}`,
      );
    }
  };

  // One menu for every card; each item mirrors a control on the card.
  const issueMenu = useContextMenu<ProjectIssue>();
  /** Opens the card and moves to one of its fields, once the menu has
   *  handed focus back to the card. */
  const openField = (issue: ProjectIssue, id: string) => {
    setExpanded((current) => new Set([...current, issue.id]));
    requestAnimationFrame(() => document.getElementById(id)?.focus());
  };
  const issueActions = (issue: ProjectIssue): FindingMenuActions => {
    const latest = issue.occurrences[issue.occurrences.length - 1];
    const run = latest ? runsById.get(latest.run_id) : undefined;
    const cited = latest?.evidence.find((evidence) => evidenceTarget(evidence));
    const decisionValue = issue.decision_updated ? issue.status : "automatic";
    const note = noteDrafts[issue.id] ?? issue.note;
    return {
      openReport: latest && {
        description: occurrenceLabel(latest, run),
        run: () => onOpenRun(latest.run_id),
      },
      viewEvidence:
        latest && cited
          ? {
              description: sourceLabel(cited),
              run: () => onOpenRun(latest.run_id, evidenceTarget(cited)),
            }
          : undefined,
      decisionsLabel: "Lifecycle",
      decisions: LIFECYCLE.map(([value, label]) => ({
        label,
        checked: decisionValue === value,
        run: () => {
          if (decisionValue !== value) void updateIssue(issue, value, note);
        },
      })),
      decisionsBlocked: pendingIssueId !== null ? "Saving…" : undefined,
      note: {
        hasNote: Boolean(issue.note),
        run: () => openField(issue, `project-issue-note-${issue.id}`),
      },
      markdown: issueMarkdown(issue),
      quotes:
        latest?.evidence
          .filter((evidence) => evidence.quote)
          .map(exportEvidence) ?? [],
      combine:
        ledger && ledger.issues.length > 1
          ? () => openField(issue, `merge-${issue.id}`)
          : undefined,
    };
  };

  // Stable callbacks for the memoized cards. Lifecycle and merge read the
  // latest render's state through a ref, as a handler made during that
  // render would.
  const toggleExpanded = useCallback(
    (issueId: string) =>
      setExpanded((current) => {
        const next = new Set(current);
        if (next.has(issueId)) next.delete(issueId);
        else next.add(issueId);
        return next;
      }),
    [],
  );
  const changeNoteDraft = useCallback(
    (issueId: string, note: string) =>
      setNoteDrafts((current) => ({ ...current, [issueId]: note })),
    [],
  );
  const changeMergeTarget = useCallback(
    (issueId: string, targetId: string) =>
      setMergeTargets((current) => ({ ...current, [issueId]: targetId })),
    [],
  );
  const latestActions = useRef({ updateIssue, mergeIssue });
  useLayoutEffect(() => {
    latestActions.current = { updateIssue, mergeIssue };
  });
  const updateIssueLatest = useCallback(
    (issue: ProjectIssue, status: string, note: string) =>
      void latestActions.current.updateIssue(issue, status, note),
    [],
  );
  const mergeIssueLatest = useCallback(
    (issue: ProjectIssue) => void latestActions.current.mergeIssue(issue),
    [],
  );

  if (loading && !ledger) {
    return (
      <div className="rounded-xl border border-gray-200 px-4 py-10 text-center text-sm text-gray-500 dark:border-gray-800 dark:text-gray-400">
        Refreshing findings…
      </div>
    );
  }

  return (
    <section className="finding-ledger">
      <div className="flex flex-wrap items-start gap-4">
        <div className="min-w-0 flex-[1_1_14rem]">
          <h2 className="text-sm font-semibold text-gray-900 dark:text-gray-100">
            Findings across reviews
          </h2>
          <p className="mt-1 max-w-3xl text-xs leading-5 text-ink-muted">
            Pipeline links matching findings across reports. Findings stay open
            until you mark them addressed.
          </p>
        </div>
        <div className="flex gap-2">
          <button
            type="button"
            disabled={loading}
            onClick={() => void refresh()}
            className="rounded-lg border border-gray-300 px-3 py-1.5 text-ui-label text-gray-600 disabled:opacity-40 dark:border-gray-700 dark:text-gray-300"
          >
            {loading ? "Refreshing…" : "Refresh"}
          </button>
          <button
            type="button"
            disabled={!ledger || visibleIssues.length === 0}
            onClick={() => void exportVisible()}
            className="rounded-lg border border-gray-300 px-3 py-1.5 text-ui-label text-gray-600 disabled:opacity-40 dark:border-gray-700 dark:text-gray-300"
          >
            Export visible
          </button>
        </div>
      </div>

      {error && (
        <div
          role="alert"
          className="mt-4 rounded-lg border border-danger bg-danger-soft p-3 text-xs text-danger"
        >
          {error}
          <ReportIssueLink />
        </div>
      )}
      {ledger && ledger.warnings.length > 0 && (
        <details className="mt-4 rounded-lg border border-warning bg-warning-soft px-3 py-2 text-xs text-warning">
          <summary>
            {ledger.warnings.length} run
            {ledger.warnings.length === 1 ? " was" : "s were"} not fully
            included
          </summary>
          <ul className="mt-2 list-disc space-y-1 pl-5">
            {ledger.warnings.map((warning, index) => (
              <li key={`${index}-${warning}`}>{warning}</li>
            ))}
          </ul>
        </details>
      )}

      <div className="finding-counts mt-5 grid gap-2">
        {(["open", "regressed", "addressed", "dismissed"] as const).map(
          (status) => (
            <button
              key={status}
              type="button"
              onClick={() =>
                setStatusFilter(statusFilter === status ? "all" : status)
              }
              className={`rounded-xl border px-3 py-2.5 text-left transition-colors ${statusFilter === status ? "border-gray-500 ring-1 ring-gray-400" : "border-gray-200 dark:border-gray-800"}`}
            >
              <span className="block text-ui-meta font-medium uppercase tracking-wide text-ink-muted">
                {status}
              </span>
              <span className="mt-1 block text-xl font-semibold text-gray-950 dark:text-gray-50">
                {counts[status]}
              </span>
            </button>
          ),
        )}
      </div>

      <div className="finding-filters mt-4 grid items-end gap-2">
        <input
          aria-label="Search collection findings"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder="Search titles, locations, notes, or report text…"
          className="ui-input min-w-0"
        />
        <FindingFilter
          label="Status"
          value={statusFilter}
          onChange={setStatusFilter}
        >
          <option value="all">All statuses</option>
          <option value="open">Open</option>
          <option value="regressed">Regressed</option>
          <option value="addressed">Addressed</option>
          <option value="dismissed">Dismissed</option>
        </FindingFilter>
        <FindingFilter
          label="Severity"
          value={severityFilter}
          onChange={setSeverityFilter}
        >
          <option value="all">All severities</option>
          {severities.map((severity) => (
            <option key={severity} value={severity}>
              {severity}
            </option>
          ))}
        </FindingFilter>
        <FindingFilter
          label="Review design"
          value={workflowFilter}
          onChange={setWorkflowFilter}
        >
          <option value="all">All review designs</option>
          {workflows.map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </FindingFilter>
        <FindingFilter label="Report" value={runFilter} onChange={setRunFilter}>
          <option value="all">All reports</option>
          {project.run_ids.map((runId) => {
            const run = runsById.get(runId);
            return (
              <option key={runId} value={runId}>
                {run?.title || run?.input_name || runId}
              </option>
            );
          })}
        </FindingFilter>
      </div>

      <div className="mt-4 space-y-3">
        {visibleIssues.map((issue) => (
          <IssueCard
            key={issue.id}
            issue={issue}
            isExpanded={expanded.has(issue.id)}
            noteDraft={noteDrafts[issue.id]}
            mergeTarget={mergeTargets[issue.id]}
            noteReadOnly={combining || !!readOnly}
            pending={pendingIssueId !== null || combining || !!readOnly}
            allIssues={ledger?.issues}
            runsById={runsById}
            onOpenRun={onOpenRun}
            onToggle={toggleExpanded}
            onNoteChange={changeNoteDraft}
            onMergeTargetChange={changeMergeTarget}
            onUpdate={updateIssueLatest}
            onMerge={mergeIssueLatest}
            onContextMenu={issueMenu.onContextMenu}
            onMenuKey={issueMenu.onMenuKey}
          />
        ))}
        {!loading && !error && visibleIssues.length === 0 && (
          <div className="rounded-xl border border-dashed border-gray-300 px-5 py-10 text-center dark:border-gray-700">
            <p className="text-sm text-gray-600 dark:text-gray-300">
              {ledger?.issues.length
                ? "No findings match these filters."
                : "These reports contain no individual findings. You can still read their full text."}
            </p>
          </div>
        )}
        <ContextMenu
          menu={issueMenu}
          label={
            issueMenu.target
              ? `Actions for ${issueMenu.target.title}`
              : "Finding actions"
          }
        >
          {issueMenu.target && (
            <FindingMenuItems actions={issueActions(issueMenu.target)} />
          )}
        </ContextMenu>
      </div>
    </section>
  );
}
