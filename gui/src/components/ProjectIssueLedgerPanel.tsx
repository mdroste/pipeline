import {
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { reportExportClient } from "../lib/reportExportClient";
import { reviewCollectionClient } from "../lib/reviewCollectionClient";
import { confirmDialog } from "./DialogService";
import type {
  Project,
  ProjectIssue,
  ProjectIssueLedger,
  ProjectIssueStatus,
} from "../lib/reviewCollectionTypes";
import type { RunSummary } from "../lib/reviewTypes";
import type { ArtifactSelectionTarget } from "../lib/artifactTypes";
import { workbenchErrorMessage } from "../lib/workbenchError";
import {
  Button,
  ContextMenu,
  EmptyState,
  Notice,
  Skeleton,
  useContextMenu,
} from "../ui";
import FindingMenuItems, { type FindingMenuActions } from "./FindingMenuItems";
import ReportIssueLink from "./ReportIssueLink";
import FindingFilter from "./FindingFilter";
import { filterIssues } from "./issue-ledger/filterIssues";
import { IssueCard } from "./issue-ledger/IssueCard";
import {
  evidenceTarget,
  exportEvidence,
  exportLedger,
  issueMarkdown,
  LIFECYCLE,
  occurrenceLabel,
  sourceLabel,
  STATUS_LABELS,
} from "./issue-ledger/presentation";
import { severityRank } from "../lib/issues";

interface Props {
  onNotesChange?: (state: "clean" | "dirty" | "saving") => void;
  readOnly?: boolean;
  project: Project;
  runs: RunSummary[];
  onOpenRun: (runId: string, source?: ArtifactSelectionTarget) => void;
}

/** A failure in the ledger: what failed and the reason. */
interface LedgerError {
  lead: string;
  detail: string;
  /** The ledger did not load, so Retry loads it again. */
  load?: boolean;
}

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
  const [error, setError] = useState<LedgerError | null>(null);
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
        setError({
          lead: "Couldn't load the findings.",
          detail: workbenchErrorMessage(caught),
          load: true,
        });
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
          severityRank(left.toLowerCase()) -
            severityRank(right.toLowerCase()) || left.localeCompare(right),
      ),
    [ledger],
  );

  const visibleIssues = useMemo(
    () =>
      filterIssues(ledger?.issues ?? [], {
        search,
        status: statusFilter,
        severity: severityFilter,
        workflow: workflowFilter,
        run: runFilter,
      }),
    [ledger, runFilter, search, severityFilter, statusFilter, workflowFilter],
  );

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
      // A decision or note saved elsewhere since this ledger loaded is
      // refused rather than overwritten.
      const updated = await reviewCollectionClient.updateIssue({
        projectId: project.id,
        issueId: issue.id,
        status,
        note,
        expectedUpdated: issue.updated,
      });
      if (scope !== scopeRef.current) return;
      // The saved note may differ from the draft (the backend trims it).
      dropDrafts([issue.id], note);
      installLedger(updated);
    } catch (caught) {
      if (scope === scopeRef.current)
        setError({
          lead: "Couldn't save the finding.",
          detail: workbenchErrorMessage(caught),
        });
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
      setError({
        lead: "Couldn't combine the findings.",
        detail: "Save the notes on both findings first.",
      });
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
        expectedSourceUpdated: issue.updated,
        expectedTargetUpdated: target.updated,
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
        setError({
          lead: "Couldn't combine the findings.",
          detail: workbenchErrorMessage(caught),
        });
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
      setError({
        lead: "Couldn't export the findings.",
        detail: workbenchErrorMessage(caught),
      });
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
    return <Skeleton label="Loading findings…" lines={4} />;
  }
  const filtered =
    search.trim() !== "" ||
    [statusFilter, severityFilter, workflowFilter, runFilter].some(
      (value) => value !== "all",
    );
  const clearFilters = () => {
    setSearch("");
    setStatusFilter("all");
    setSeverityFilter("all");
    setWorkflowFilter("all");
    setRunFilter("all");
  };

  return (
    <section className="finding-ledger">
      <div className="flex flex-wrap items-start gap-4">
        <div className="min-w-0 flex-[1_1_14rem]">
          <h2 className="text-sm font-semibold text-ink">
            Findings across reviews
          </h2>
          <p className="mt-1 max-w-3xl text-xs leading-5 text-ink-muted">
            Pipeline links matching findings across reports. Findings stay open
            until you mark them addressed.
          </p>
        </div>
        <div className="flex gap-2">
          <Button size="sm" disabled={loading} onClick={() => void refresh()}>
            {loading ? "Refreshing…" : "Refresh"}
          </Button>
          <Button
            size="sm"
            disabled={!ledger || visibleIssues.length === 0}
            onClick={() => void exportVisible()}
          >
            Export visible
          </Button>
        </div>
      </div>

      {error && (
        <Notice
          tone="error"
          role="alert"
          className="mt-4"
          title={error.lead}
          action={
            error.load || error.detail.includes("changed elsewhere") ? (
              <Button size="sm" onClick={() => void refresh()}>
                {error.load ? "Retry" : "Reload findings"}
              </Button>
            ) : undefined
          }
        >
          {error.detail}
          {!error.detail.includes("changed elsewhere") && <ReportIssueLink />}
        </Notice>
      )}
      {ledger && ledger.warnings.length > 0 && (
        <Notice tone="warning" className="mt-4">
          <details>
            <summary className="cursor-pointer">
              {ledger.warnings.length === 1
                ? "1 report was not fully included."
                : `${ledger.warnings.length} reports were not fully included.`}
            </summary>
            <ul className="mt-2 list-disc space-y-1 pl-5">
              {ledger.warnings.map((warning, index) => (
                <li key={`${index}-${warning}`}>{warning}</li>
              ))}
            </ul>
          </details>
        </Notice>
      )}

      <div className="finding-counts mt-5 grid gap-2">
        {(["open", "regressed", "addressed", "dismissed"] as const).map(
          (status) => (
            <Button
              key={status}
              align="start"
              aria-pressed={statusFilter === status}
              onClick={() =>
                setStatusFilter(statusFilter === status ? "all" : status)
              }
              className={`flex-col items-start gap-0 rounded-xl py-2.5 transition-colors ${statusFilter === status ? "border-selection-indicator ring-1 ring-selection-indicator" : "border-line"}`}
            >
              <span className="block text-ui-meta font-medium text-ink-muted">
                {STATUS_LABELS[status]}
              </span>
              <span className="mt-1 block text-xl font-semibold text-ink">
                {counts[status]}
              </span>
            </Button>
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
          options={[
            { value: "all", label: "All statuses" },
            { value: "open", label: "Open" },
            { value: "regressed", label: "Regressed" },
            { value: "addressed", label: "Addressed" },
            { value: "dismissed", label: "Dismissed" },
          ]}
        />
        <FindingFilter
          label="Severity"
          value={severityFilter}
          onChange={setSeverityFilter}
          options={[
            { value: "all", label: "All severities" },
            ...severities.map((severity) => ({
              value: severity,
              label: severity,
            })),
          ]}
        />
        <FindingFilter
          label="Workflow"
          value={workflowFilter}
          onChange={setWorkflowFilter}
          options={[
            { value: "all", label: "All workflows" },
            ...workflows.map(([id, name]) => ({ value: id, label: name })),
          ]}
        />
        <FindingFilter
          label="Report"
          value={runFilter}
          onChange={setRunFilter}
          options={[
            { value: "all", label: "All reports" },
            ...project.run_ids.map((runId) => {
              const run = runsById.get(runId);
              return {
                value: runId,
                label: run?.title || run?.input_name || runId,
              };
            }),
          ]}
        />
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
        {!loading &&
          !error &&
          visibleIssues.length === 0 &&
          (ledger?.issues.length ? (
            <EmptyState
              title="No matches."
              action={
                filtered ? (
                  <Button size="sm" onClick={clearFilters}>
                    Clear filters
                  </Button>
                ) : undefined
              }
            />
          ) : (
            <EmptyState
              title="No findings in these reports."
              description="These reports contain no individual findings. You can still read their full text."
            />
          ))}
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
