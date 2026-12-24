// The Findings tab: a quiet list of a report's findings with filters, sort,
// keyboard triage and the researcher's notes. On a wide report the list sits
// beside the selected finding; on a narrow one a finding opens under its row.
// Notes persistence lives in report-workspace/useFindingNotes, rows in
// FindingRow, the finding itself in FindingDetail.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { Issue, IssueEvidence } from "../lib/issues";
import { severityRank } from "../lib/issues";
import { reportExportClient } from "../lib/reportExportClient";
import { reportFindingOrder } from "../lib/reportPresentation";
import { reportFileName } from "../lib/reportFileNames";
import useContainerWidth from "../hooks/useContainerWidth";
import { ContextMenu, useContextMenu } from "../ui";
import Button from "../ui/Button";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import FindingMenuItems, { type FindingMenuActions } from "./FindingMenuItems";
import { useArtifactLabels } from "./report-viewer/artifactLabels";
import { evidenceLabel, opensEvidence } from "./report-viewer/evidenceLabel";
import FindingDetail from "./report-workspace/FindingDetail";
import {
  FindingKeyHint,
  handleFindingKey,
} from "./report-workspace/findingKeys";
import {
  findingMarkdown,
  findingQuotes,
  findingsMarkdown,
} from "./report-workspace/findingNotes";
import FindingRow from "./report-workspace/FindingRow";
import FindingsToolbar, {
  type FindingCounts,
  type FindingFilters,
} from "./report-workspace/FindingsToolbar";
import {
  findingQuoteCheck,
  matchesQuoteFilter,
  type QuoteFilter,
} from "./report-workspace/quoteStatus";
import {
  REVISION_STATUS_LABELS,
  useFindingRevisions,
  type RevisionStatus,
} from "./report-workspace/ReportRevisions";
import useFindingNotes from "./report-workspace/useFindingNotes";
import { confirmDialog } from "./DialogService";
import ReportIssueLink from "./ReportIssueLink";
import { workbenchErrorMessage } from "../lib/workbenchError";

/** The width from which the list sits beside the selected finding. */
export const FINDINGS_SPLIT_MIN_WIDTH = 640;

interface Props {
  issues: Issue[];
  runId: string | null;
  /** Opens a citation; the finding lets Sources offer a way back to it. */
  onOpenEvidence?: (evidence: IssueEvidence, issue?: Issue) => void;
  /** The run saved no page images, so a page alone opens nothing. */
  pagesUnavailable?: boolean;
  exportEnabled?: boolean;
  initialFindingId?: string;
  /** The report numbers the published list as is, rather than by category. */
  paperOrder?: boolean;
  /** Focus this finding again, for example on returning from Sources. */
  focusRequest?: { key: number; id: string } | null;
  /** Show only findings whose quotes match, as the header's quote chip asks. */
  quoteRequest?: { key: number; filter: QuoteFilter } | null;
  /** The reviewed file, which names the exported findings file. */
  documentPath?: string | null;
}

const RATED_SEVERITIES = ["high", "medium", "low"];
const isUnrated = (severity: string) => !RATED_SEVERITIES.includes(severity);
const DEFAULT_FILTERS: FindingFilters = {
  severity: "all",
  status: "all",
  quote: "all",
  search: "",
  sort: "report",
};

export default function IssuesTable({
  issues,
  runId,
  onOpenEvidence,
  pagesUnavailable = false,
  exportEnabled = true,
  initialFindingId,
  paperOrder = false,
  focusRequest = null,
  quoteRequest = null,
  documentPath,
}: Props) {
  const [frame, width] = useContainerWidth<HTMLDivElement>();
  const split = (width ?? 0) >= FINDINGS_SPLIT_MIN_WIDTH;
  const root = useRef<HTMLDivElement>(null);
  const detailPane = useRef<HTMLDivElement>(null);
  const followedFinding = useRef<string | undefined>(undefined);
  const labels = useArtifactLabels();
  const notes = useFindingNotes(runId);
  const { annotations, loaded: annotationsLoaded, setNote } = notes;
  const revisions = useFindingRevisions();
  const [filters, setFilters] = useState<FindingFilters>(DEFAULT_FILTERS);
  const changeFilters = (next: Partial<FindingFilters>) =>
    setFilters((old) => ({ ...old, ...next }));
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [selected, setSelected] = useState<string | undefined>(
    initialFindingId,
  );

  const rowOf = (id: string) =>
    Array.from(
      root.current?.querySelectorAll<HTMLElement>("[data-review-issue]") ?? [],
    ).find((item) => item.dataset.reviewIssue === id);

  useEffect(() => {
    if (!initialFindingId) return;
    setFilters((old) => ({ ...DEFAULT_FILTERS, sort: old.sort }));
    setSelected(initialFindingId);
    setExpanded((old) => new Set([...old, initialFindingId]));
  }, [initialFindingId]);
  useEffect(() => {
    if (
      !initialFindingId ||
      !expanded.has(initialFindingId) ||
      followedFinding.current === initialFindingId
    )
      return;
    const target = rowOf(initialFindingId);
    target?.scrollIntoView?.({ block: "center" });
    target?.focus({ preventScroll: true });
    if (target) followedFinding.current = initialFindingId;
  }, [initialFindingId, expanded]);
  // Returning from Sources puts focus back on the finding without moving the
  // list, which the tab panel has already scrolled back to where it was.
  useEffect(() => {
    if (!focusRequest) return;
    const target = rowOf(focusRequest.id);
    target?.scrollIntoView?.({ block: "nearest" });
    target?.focus({ preventScroll: true });
  }, [focusRequest]);
  useEffect(() => {
    if (!quoteRequest) return;
    setFilters((old) => ({
      ...DEFAULT_FILTERS,
      sort: old.sort,
      quote: quoteRequest.filter,
    }));
  }, [quoteRequest]);
  // A finding chosen beside the detail stays open when the list narrows.
  useEffect(() => {
    if (!split && selected)
      setExpanded((old) =>
        old.has(selected) ? old : new Set([...old, selected]),
      );
    // Only a change of layout opens it, not each new selection.
  }, [split]);

  const toggle = useCallback(
    (id: string) => {
      setSelected(id);
      if (split) return;
      setExpanded((prev) => {
        const next = new Set(prev);
        next.has(id) ? next.delete(id) : next.add(id);
        return next;
      });
    },
    [split],
  );
  const focusRow = useCallback(
    (id: string) => {
      if (split) setSelected(id);
    },
    [split],
  );

  // Report order numbers the findings as the report does; severity order is
  // a stable sort of it, so equal severities keep their report order.
  const reportOrder = useMemo(
    () => reportFindingOrder(issues, paperOrder),
    [issues, paperOrder],
  );
  const numbers = useMemo(
    () => new Map(reportOrder.map((issue, index) => [issue.id, index + 1])),
    [reportOrder],
  );
  const sorted = useMemo(
    () =>
      filters.sort === "report"
        ? reportOrder
        : [...reportOrder].sort(
            (a, b) => severityRank(a.severity) - severityRank(b.severity),
          ),
    [reportOrder, filters.sort],
  );
  const quotes = useMemo(
    () => new Map(issues.map((issue) => [issue.id, findingQuoteCheck(issue)])),
    [issues],
  );
  const statusOf = (id: string): RevisionStatus | undefined =>
    revisions?.(id)?.status;
  const hasUnrated = issues.some((issue) => isUnrated(issue.severity));
  const severities = [
    "all",
    ...RATED_SEVERITIES,
    ...(hasUnrated ? ["unrated"] : []),
  ];
  // The unrated choice goes away with the last issue that needed it.
  const activeSeverity = severities.includes(filters.severity)
    ? filters.severity
    : "all";
  const activeStatus = revisions ? filters.status : "all";
  const counts: FindingCounts = useMemo(() => {
    const severity: Record<string, number> = {};
    const status = { new: 0, planned: 0, addressed: 0, dismissed: 0 };
    const quote = { needs: 0, found: 0, partial: 0, not_found: 0 };
    let checked = false;
    for (const issue of issues) {
      const key = isUnrated(issue.severity) ? "unrated" : issue.severity;
      severity[key] = (severity[key] ?? 0) + 1;
      const revision = revisions?.(issue.id)?.status;
      if (revision) status[revision] += 1;
      const check = quotes.get(issue.id);
      if (check) {
        checked = true;
        quote[check] += 1;
        if (check !== "found") quote.needs += 1;
      }
    }
    return {
      total: issues.length,
      severity,
      status: revisions ? status : null,
      quote: checked ? quote : null,
    };
  }, [issues, quotes, revisions]);
  // What a search looks through, lowercased once per issue list rather than
  // once per issue on every keystroke: the text, reviewers and evidence.
  const haystacks = useMemo(
    () =>
      new Map(
        issues.map((issue) => [
          issue.id,
          [
            issue.title,
            issue.body,
            issue.section,
            ...(issue.sources ?? []),
            ...(issue.evidence ?? []).flatMap((item) => [
              item.quote,
              item.description,
            ]),
          ]
            .filter(Boolean)
            .join(" ")
            .toLowerCase(),
        ]),
      ),
    [issues],
  );
  const visible = useMemo(() => {
    const needle = filters.search.trim().toLowerCase();
    return sorted.filter((issue) => {
      if (
        activeSeverity === "unrated"
          ? !isUnrated(issue.severity)
          : activeSeverity !== "all" && issue.severity !== activeSeverity
      )
        return false;
      if (activeStatus !== "all" && statusOf(issue.id) !== activeStatus)
        return false;
      if (!matchesQuoteFilter(quotes.get(issue.id) ?? null, filters.quote))
        return false;
      return !needle || haystacks.get(issue.id)!.includes(needle);
    });
    // statusOf reads `revisions`.
  }, [
    activeSeverity,
    activeStatus,
    filters,
    haystacks,
    quotes,
    revisions,
    sorted,
  ]);
  // Beside the list, the finding on show: the chosen one while it is
  // visible, else the first that is.
  const shown = split
    ? (visible.find((issue) => issue.id === selected) ?? visible[0])
    : undefined;

  const exportFindings = async () => {
    try {
      // The backend runs the native save dialog and writes only to the
      // user-chosen path; the webview never supplies a filesystem path.
      await reportExportClient.saveText({
        content: findingsMarkdown(reportOrder, annotations, labels),
        suggestedName: reportFileName(documentPath, "findings", "md"),
      });
    } catch (error) {
      notes.setError({
        operation: "export",
        message: workbenchErrorMessage(error),
      });
    }
  };

  const canOpenEvidence = (evidence: IssueEvidence) =>
    opensEvidence(evidence, onOpenEvidence, pagesUnavailable);
  const issueById = (id: string) => issues.find((issue) => issue.id === id);
  const openFirstEvidence = (issue: Issue) => {
    const evidence = (issue.evidence ?? []).find(canOpenEvidence);
    if (!evidence || !onOpenEvidence) return false;
    onOpenEvidence(evidence, issue);
    return true;
  };
  // Runs after the menu or a key hands focus back to the list.
  const focusLater = (find: () => HTMLElement | null | undefined) =>
    requestAnimationFrame(() => find()?.focus());
  const openNote = (id: string) => {
    setSelected(id);
    if (!split) setExpanded((old) => new Set([...old, id]));
    focusLater(() =>
      (split ? detailPane.current : rowOf(id))?.querySelector<HTMLElement>(
        "[data-finding-note]",
      ),
    );
  };

  // The menu keeps copying, evidence and report notes close to the text.
  const findingMenu = useContextMenu<Issue>();
  const findingActions = (issue: Issue): FindingMenuActions => {
    const evidence = issue.evidence ?? [];
    const cited = evidence.findIndex(canOpenEvidence);
    return {
      viewEvidence:
        cited >= 0 && onOpenEvidence
          ? {
              description: evidenceLabel(evidence[cited], cited, labels),
              run: () => onOpenEvidence(evidence[cited], issue),
            }
          : undefined,
      note: annotationsLoaded
        ? {
            hasNote: Boolean(annotations[issue.id]?.note?.trim()),
            run: () => openNote(issue.id),
          }
        : undefined,
      markdown: findingMarkdown(issue, labels),
      quotes: findingQuotes(issue, labels),
    };
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLDivElement>) =>
    handleFindingKey(event, {
      current: (target) =>
        target.closest<HTMLElement>("[data-review-issue]")?.dataset
          .reviewIssue ??
        (target.closest(".finding-detail-pane") ? shown?.id : undefined),
      enter: split
        ? (id) => {
            setSelected(id);
            requestAnimationFrame(() =>
              detailPane.current?.focus({ preventScroll: true }),
            );
          }
        : undefined,
      evidence: (id) => {
        const issue = issueById(id);
        return !!issue && openFirstEvidence(issue);
      },
      note: (id) => {
        if (annotationsLoaded) openNote(id);
      },
      add: revisions
        ? (id) => {
            const revision = revisions(id);
            if (!revision?.add || revision.busy) return false;
            revision.add();
            return true;
          }
        : undefined,
      dismiss: revisions
        ? (id) => {
            const revision = revisions(id);
            if (!revision?.dismiss || revision.busy) return false;
            revision.dismiss();
            return true;
          }
        : undefined,
    });

  const error = notes.error;
  const notice = error && (
    <Notice
      tone="error"
      role="alert"
      title={
        error.operation === "export"
          ? "Couldn't export the findings."
          : error.operation === "load"
            ? "Couldn't load your notes."
            : "Couldn't save your notes."
      }
      action={
        <>
          {error.operation !== "export" && (
            <Button size="sm" onClick={notes.retry}>
              Retry
            </Button>
          )}
          {runId && error.operation === "save" && (
            <Button
              size="sm"
              variant="quiet"
              onClick={async () => {
                if (
                  !(await confirmDialog(
                    "Your unsaved notes on this report will be lost, and the last saved notes shown instead.",
                    {
                      title: "Discard unsaved notes?",
                      confirmLabel: "Discard and reload",
                      destructive: true,
                    },
                  )) ||
                  !notes.isCurrent()
                )
                  return;
                notes.discardAndReload();
              }}
            >
              Reload saved notes
            </Button>
          )}
        </>
      }
    >
      <p>{error.message}</p>
      <ReportIssueLink />
    </Notice>
  );

  const row = (issue: Issue) => {
    const status = statusOf(issue.id);
    const open = !split && expanded.has(issue.id);
    return (
      <FindingRow
        key={issue.id}
        issue={issue}
        number={numbers.get(issue.id) ?? 0}
        total={issues.length}
        annotation={annotations[issue.id]}
        isOpen={open}
        isSelected={issue.id === shown?.id}
        split={split}
        isCurrent={issue.id === initialFindingId}
        annotationsLoaded={annotationsLoaded}
        savedAt={open ? notes.savedAt : null}
        pagesUnavailable={pagesUnavailable}
        revisionStatus={status ? REVISION_STATUS_LABELS[status] : undefined}
        quote={quotes.get(issue.id) ?? null}
        onOpenEvidence={onOpenEvidence}
        onNote={setNote}
        onToggle={toggle}
        onFocusRow={focusRow}
        onContextMenu={findingMenu.onContextMenu}
        onMenuKey={findingMenu.onMenuKey}
      />
    );
  };
  const empty =
    issues.length === 0 ? (
      <EmptyState
        title="No findings."
        description="The reviewers reported no problems that passed checks."
      />
    ) : visible.length === 0 ? (
      <EmptyState
        title="No matches."
        action={
          <Button
            size="sm"
            onClick={() =>
              setFilters((old) => ({ ...DEFAULT_FILTERS, sort: old.sort }))
            }
          >
            Clear filters
          </Button>
        }
      />
    ) : null;
  const list = (
    <div className="finding-list">
      {visible.map(row)}
      {empty}
      <ContextMenu
        menu={findingMenu}
        label={
          findingMenu.target
            ? `Actions for ${findingMenu.target.title}`
            : "Finding actions"
        }
      >
        {findingMenu.target && (
          <FindingMenuItems actions={findingActions(findingMenu.target)} />
        )}
      </ContextMenu>
    </div>
  );
  const toolbar = (
    <FindingsToolbar
      filters={{ ...filters, severity: activeSeverity, status: activeStatus }}
      counts={counts}
      severities={severities}
      onChange={changeFilters}
      onExport={() => void exportFindings()}
      exportDisabled={
        !exportEnabled || !annotationsLoaded || issues.length === 0
      }
      notesLoading={!annotationsLoaded}
      notice={notice}
      keyHint={issues.length > 0 && <FindingKeyHint revisions={!!revisions} />}
    />
  );
  const preview = !runId && (
    <p className="px-4 py-3 text-ui-meta text-ink-muted">
      Notes in this preview are temporary.
    </p>
  );

  return (
    <div ref={frame} className={split ? "h-full" : undefined}>
      <div
        ref={root}
        onKeyDown={onKeyDown}
        className={
          split
            ? "finding-split flex h-full min-h-0 flex-col"
            : "mx-auto max-w-4xl pb-6"
        }
      >
        {toolbar}
        {split ? (
          <div className="flex min-h-0 flex-1">
            <div className="w-64 shrink-0 overflow-y-auto border-r border-line">
              {list}
              {preview}
            </div>
            <div
              ref={detailPane}
              tabIndex={-1}
              role="region"
              aria-label={
                shown ? `Finding ${numbers.get(shown.id) ?? ""}` : "Finding"
              }
              className="finding-detail-pane min-w-0 flex-1 overflow-y-auto px-6 py-5"
            >
              {shown && (
                <FindingDetail
                  key={shown.id}
                  issue={shown}
                  number={numbers.get(shown.id) ?? 0}
                  total={issues.length}
                  annotation={annotations[shown.id]}
                  annotationsLoaded={annotationsLoaded}
                  savedAt={notes.savedAt}
                  pagesUnavailable={pagesUnavailable}
                  onOpenEvidence={onOpenEvidence}
                  onNote={setNote}
                />
              )}
            </div>
          </div>
        ) : (
          <>
            {list}
            {preview}
          </>
        )}
      </div>
    </div>
  );
}
