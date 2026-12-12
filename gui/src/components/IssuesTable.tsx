import {
  memo,
  useCallback,
  useState,
  useMemo,
  useEffect,
  useRef,
  type KeyboardEvent,
  type MouseEvent,
} from "react";
import { reportExportClient } from "../lib/reportExportClient";
import { reviewHistoryClient } from "../lib/reviewHistoryClient";
import type { Issue, IssueEvidence } from "../lib/issues";
import { doiUrl, severityRank } from "../lib/issues";
import { Icon } from "../ui/icons";
import { ContextMenu, useContextMenu } from "../ui";
import { keepsNativeMenu } from "../lib/nativeContextMenu";
import FindingMenuItems, { type FindingMenuActions } from "./FindingMenuItems";
import SafeMarkdownLink from "./SafeMarkdownLink";
import { EvidenceVerificationBadge } from "./report-workspace/EvidenceVerificationBadge";
import CompactMarkdown, {
  InlineMathText,
} from "./report-viewer/CompactMarkdown";
import { confirmDialog } from "./DialogService";
import ReportIssueLink from "./ReportIssueLink";

// A report can unmount while its final write is pending. Keep the latest
// unacknowledged snapshot and serialize writes across successive table mounts.
interface DecisionBase {
  text: string;
}
const pendingDecisions = new Map<
  string,
  { content: string; base: DecisionBase }
>();
const decisionWrites = new Map<string, Promise<void>>();
function enqueueSave(runId: string, value: Annotations, base: DecisionBase) {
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

interface Props {
  issues: Issue[];
  runId: string | null;
  onOpenEvidence?: (evidence: IssueEvidence) => void;
  /** The run saved no page images, so a page alone opens nothing. */
  pagesUnavailable?: boolean;
  exportEnabled?: boolean;
  initialFindingId?: string;
}

type Verdict = "accept" | "reject" | "done" | "";
interface Annotation {
  status: Verdict;
  note: string;
}
type Annotations = Record<string, Annotation>;

const SEVERITY_STYLES: Record<string, string> = {
  high: "ui-tone-error",
  medium: "ui-tone-attention",
  low: "ui-tone-idle",
};

function sevStyle(sev: string): string {
  return SEVERITY_STYLES[sev] || "ui-tone-idle";
}

const VERDICT_STYLES: Record<Verdict, string> = {
  accept: "ui-tone-success ui-decision-selected",
  reject: "ui-tone-error ui-decision-selected",
  done: "ui-tone-idle ui-decision-selected",
  "": "",
};

const VERDICT_LABELS = { accept: "Accept", reject: "Reject", done: "Done" };

function evidenceCitation(item: IssueEvidence): string {
  const references = [
    item.page ? `p. ${item.page}` : "",
    item.lineStart
      ? `line ${item.lineStart}${item.lineEnd && item.lineEnd !== item.lineStart ? `–${item.lineEnd}` : ""}`
      : "",
    item.nodeId ? `node ${item.nodeId}` : "",
    item.assetId ? `asset ${item.assetId}` : "",
    item.artifactPath ? `artifact ${item.artifactPath}` : "",
    item.sourcePath ? `source ${item.sourcePath}` : "",
    item.sourceHash ? `source hash ${item.sourceHash}` : "",
    item.url ?? "",
    item.doi ? doiUrl(item.doi) : "",
    item.publisher ?? "",
    item.accessedAt ? `accessed ${item.accessedAt}` : "",
  ].filter(Boolean);
  const location = references.join(", ") || item.description || "source";
  const description =
    item.description && item.description !== location
      ? ` — ${item.description}`
      : "";
  return `${location}${description}${item.quote ? ` (“${item.quote}”)` : ""}`;
}

/** The label on an evidence chip: its page, file and lines, or what it is. */
function evidenceLabel(evidence: IssueEvidence, index: number): string {
  const lineLabel = evidence.lineStart
    ? `:${evidence.lineStart}${evidence.lineEnd && evidence.lineEnd !== evidence.lineStart ? `–${evidence.lineEnd}` : ""}`
    : "";
  return evidence.page
    ? `Page ${evidence.page}`
    : evidence.sourcePath
      ? `${evidence.sourcePath}${lineLabel}`
      : evidence.artifactPath
        ? `${evidence.artifactPath}${lineLabel}`
        : evidence.description ||
          evidence.assetId ||
          evidence.nodeId ||
          (lineLabel ? `Line ${lineLabel.slice(1)}` : `Source ${index + 1}`);
}

/** Whether an evidence chip opens something: a page the run saved, or a file. */
function opensEvidence(
  evidence: IssueEvidence,
  onOpenEvidence: ((evidence: IssueEvidence) => void) | undefined,
  pagesUnavailable: boolean,
): boolean {
  return (
    !!onOpenEvidence &&
    ((!!evidence.page && !pagesUnavailable) || !!evidence.artifactPath)
  );
}

/** A finding as Markdown, for Copy: title, severity, text and evidence. */
function findingMarkdown(issue: Issue): string {
  const evidence = issue.evidence?.length
    ? `\n\n**Evidence:** ${issue.evidence.map(evidenceCitation).join("; ")}`
    : "";
  return `## ${issue.title}${issue.severity ? ` _(${issue.severity})_` : ""}\n\n${issue.body}${evidence}`;
}

/** Menu labels for a decision on several selected findings. */
const BULK_LABELS = {
  accept: (count: string) => `Accept ${count}…`,
  reject: (count: string) => `Reject ${count}…`,
  done: (count: string) => `Mark ${count} done…`,
};

const RATED_SEVERITIES = ["high", "medium", "low"];
const isUnrated = (severity: string) => !RATED_SEVERITIES.includes(severity);

const issueCount = (count: number) =>
  `${count} finding${count === 1 ? "" : "s"}`;

/** Keeps the researcher's note. Notes are edited and exported on one line, so
 *  the rationale joins it there. */
function withRationale(note: string | undefined, rationale: string) {
  if (!note?.trim()) return rationale;
  return note.includes(rationale) ? note : `${note} — ${rationale}`;
}

interface IssueRowProps {
  issue: Issue;
  annotation: Annotation | undefined;
  isOpen: boolean;
  isSelected: boolean;
  /** The finding a link opened this view at. */
  isCurrent: boolean;
  annotationsLoaded: boolean;
  pagesUnavailable: boolean;
  onOpenEvidence: ((evidence: IssueEvidence) => void) | undefined;
  onVerdict: (id: string, status: Verdict) => void;
  onNote: (id: string, note: string) => void;
  onToggleExpand: (id: string) => void;
  onToggleSelected: (id: string) => void;
  onContextMenu: (issue: Issue) => (event: MouseEvent<HTMLElement>) => void;
  onMenuKey: (issue: Issue, event: KeyboardEvent<HTMLElement>) => boolean;
}

/** One finding card. Memoized so typing a note re-renders only its own card:
 *  each prop is this card's data or a callback that keeps its identity. */
const IssueRow = memo(function IssueRow({
  issue,
  annotation: ann,
  isOpen,
  isSelected,
  isCurrent,
  annotationsLoaded,
  pagesUnavailable,
  onOpenEvidence,
  onVerdict,
  onNote,
  onToggleExpand,
  onToggleSelected,
  onContextMenu,
  onMenuKey,
}: IssueRowProps) {
  return (
    <div
      data-review-issue={issue.id}
      tabIndex={-1}
      onContextMenu={onContextMenu(issue)}
      onKeyDown={(event) => {
        // The note field keeps the platform's own menu key.
        if (!keepsNativeMenu(event.target, null)) onMenuKey(issue, event);
      }}
      aria-current={isCurrent ? "location" : undefined}
      className={`border rounded-lg bg-white dark:bg-gray-900 transition-colors ${
        ann?.status === "reject"
          ? "border-danger opacity-60"
          : ann?.status === "accept"
            ? "border-success"
            : "border-gray-200 dark:border-gray-800"
      }`}
    >
      <div className="flex items-start gap-3 px-3 py-2.5">
        <input
          type="checkbox"
          className="mt-1 shrink-0"
          aria-label={`Select finding: ${issue.title}`}
          checked={isSelected}
          disabled={!annotationsLoaded}
          onChange={() => onToggleSelected(issue.id)}
        />
        <span
          className={`mt-0.5 w-14 px-1.5 py-0.5 rounded text-center text-ui-meta font-medium uppercase shrink-0 ${sevStyle(issue.severity)}`}
        >
          {issue.severity || "—"}
        </span>
        <button
          onClick={() => onToggleExpand(issue.id)}
          aria-expanded={isOpen}
          className="group flex min-w-0 flex-1 items-start gap-1.5 text-left"
        >
          <span className="min-w-0 flex-1">
            <span className="block text-sm font-medium text-gray-900 group-hover:text-gray-950 dark:text-gray-100 dark:group-hover:text-white">
              <InlineMathText text={issue.title} />
            </span>
            {issue.section && (
              <span className="mt-0.5 block text-xs text-gray-500 dark:text-gray-400">
                <InlineMathText text={issue.section} />
              </span>
            )}
          </span>
          <Icon
            name="chevron-down"
            className={`mt-1 h-3.5 w-3.5 shrink-0 text-gray-400 transition-transform ${isOpen ? "rotate-180" : ""}`}
          />
        </button>
        <div className="flex items-center gap-1 shrink-0">
          {(["accept", "reject", "done"] as Verdict[]).map((v) => (
            <button
              key={v}
              onClick={() => onVerdict(issue.id, v)}
              disabled={!annotationsLoaded}
              aria-label={`${v} finding: ${issue.title}`}
              aria-pressed={ann?.status === v}
              className={`px-2 py-1 rounded text-ui-label border transition-colors ${
                ann?.status === v
                  ? VERDICT_STYLES[v]
                  : "border-gray-300 dark:border-gray-600 text-gray-600 hover:bg-gray-50 hover:text-gray-900 dark:text-gray-300 dark:hover:bg-gray-800 dark:hover:text-gray-100 disabled:cursor-wait disabled:opacity-40"
              }`}
              title={v}
            >
              {VERDICT_LABELS[v as Exclude<Verdict, "">]}
            </button>
          ))}
        </div>
      </div>
      {isOpen && (
        <div className="px-3 pb-3 border-t border-gray-100 dark:border-gray-800 pt-2">
          <div className="report-content issue-body !max-w-none !p-0 text-sm">
            <CompactMarkdown markdown={issue.body} />
          </div>
          {issue.sources && issue.sources.length > 0 && (
            <p className="mt-2 text-ui-meta text-gray-500 dark:text-gray-400">
              <span className="font-semibold uppercase tracking-[0.1em] text-ui-meta">
                Reviewers:
              </span>{" "}
              {issue.sources.join(", ")}
            </p>
          )}
          {issue.evidence && issue.evidence.length > 0 && (
            <div className="mt-3 rounded-lg border border-gray-200 bg-gray-50 p-3 dark:border-gray-800 dark:bg-gray-900/70">
              <p className="text-ui-meta font-semibold uppercase tracking-[0.1em] text-gray-500 dark:text-gray-400">
                Evidence
              </p>
              <div className="mt-2 space-y-2">
                {issue.evidence.map((evidence, evidenceIndex) => {
                  const canOpen = opensEvidence(
                    evidence,
                    onOpenEvidence,
                    pagesUnavailable,
                  );
                  const label = evidenceLabel(evidence, evidenceIndex);
                  const location = (
                    <span
                      className={`inline-flex rounded-md border px-2 py-1 text-ui-meta font-medium ${
                        canOpen
                          ? "border-gray-300 bg-white text-gray-700 hover:border-gray-400 hover:text-gray-950 dark:border-gray-700 dark:bg-gray-800 dark:text-gray-300 dark:hover:text-white"
                          : "border-gray-200 text-gray-500 dark:border-gray-800 dark:text-gray-400"
                      }`}
                    >
                      {label}
                    </span>
                  );
                  return (
                    <div
                      key={`${evidence.page ?? ""}-${evidence.sourcePath ?? ""}-${evidence.nodeId ?? ""}-${evidenceIndex}`}
                      className="text-xs text-gray-600 dark:text-gray-400"
                    >
                      <div className="flex flex-wrap items-center gap-2">
                        {canOpen && onOpenEvidence ? (
                          <button
                            type="button"
                            aria-label={`View ${label} evidence`}
                            onClick={() => onOpenEvidence(evidence)}
                          >
                            {location}
                          </button>
                        ) : (
                          location
                        )}
                        <EvidenceVerificationBadge
                          status={evidence.verificationStatus}
                        />
                        {evidence.description &&
                          evidence.description !== label && (
                            <span>
                              <InlineMathText text={evidence.description} />
                            </span>
                          )}
                        {evidence.nodeId && (
                          <span className="font-mono text-ui-meta text-gray-400">
                            {evidence.nodeId}
                          </span>
                        )}
                      </div>
                      {(evidence.url ||
                        evidence.doi ||
                        evidence.publisher ||
                        evidence.accessedAt) && (
                        <p className="mt-1 flex flex-wrap gap-x-2 break-all text-ui-meta">
                          {evidence.url && (
                            <SafeMarkdownLink
                              href={evidence.url}
                              className="underline underline-offset-2"
                            >
                              {evidence.url}
                            </SafeMarkdownLink>
                          )}
                          {evidence.doi && (
                            <SafeMarkdownLink
                              href={doiUrl(evidence.doi)}
                              className="underline underline-offset-2"
                            >
                              {doiUrl(evidence.doi)}
                            </SafeMarkdownLink>
                          )}
                          {evidence.publisher && (
                            <span>{evidence.publisher}</span>
                          )}
                          {evidence.accessedAt && (
                            <span>Accessed {evidence.accessedAt}</span>
                          )}
                        </p>
                      )}
                      {evidence.quote && (
                        <blockquote className="mt-1.5 border-l-2 border-gray-300 pl-2 text-ui-meta italic text-gray-500 dark:border-gray-700 dark:text-gray-400">
                          <InlineMathText text={evidence.quote} verbatim />
                        </blockquote>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>
          )}
          <input
            aria-label={`Note for finding: ${issue.title}`}
            data-finding-note
            value={ann?.note ?? ""}
            onChange={(e) => onNote(issue.id, e.target.value)}
            disabled={!annotationsLoaded}
            placeholder="Add a note…"
            className="mt-2 w-full py-1 px-2 border border-gray-300 dark:border-gray-600 rounded text-ui-label bg-white dark:bg-gray-800 text-gray-900 dark:text-gray-200"
          />
        </div>
      )}
    </div>
  );
});

export default function IssuesTable({
  issues,
  runId,
  onOpenEvidence,
  pagesUnavailable = false,
  exportEnabled = true,
  initialFindingId,
}: Props) {
  const root = useRef<HTMLDivElement>(null);
  const followedFinding = useRef<string | undefined>(undefined);
  const [annotations, setAnnotations] = useState<Annotations>({});
  const [severityFilter, setSeverityFilter] = useState<string>("all");
  const [verdictFilter, setVerdictFilter] = useState<string>("all");
  const [issueSearch, setIssueSearch] = useState("");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [bulkVerdict, setBulkVerdict] =
    useState<Exclude<Verdict, "">>("accept");
  const [bulkRationale, setBulkRationale] = useState("");
  const [bulkResult, setBulkResult] = useState<string | null>(null);
  const [annotationsLoaded, setAnnotationsLoaded] = useState(!runId);
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  useEffect(() => {
    if (!initialFindingId) return;
    setSeverityFilter("all");
    setVerdictFilter("all");
    setIssueSearch("");
    setExpanded((old) => new Set([...old, initialFindingId]));
  }, [initialFindingId]);
  useEffect(() => {
    if (
      !initialFindingId ||
      !expanded.has(initialFindingId) ||
      followedFinding.current === initialFindingId
    )
      return;
    const target = Array.from(
      root.current?.querySelectorAll<HTMLElement>("[data-review-issue]") ?? [],
    ).find((item) => item.dataset.reviewIssue === initialFindingId);
    target?.scrollIntoView?.({ block: "center" });
    target?.focus({ preventScroll: true });
    if (target) followedFinding.current = initialFindingId;
  }, [initialFindingId, expanded]);
  const annotationsRef = useRef<Annotations>({});
  const baseRef = useRef<DecisionBase>({ text: "{}" });
  const loadedRunRef = useRef<string | null>(null);
  const dirtyRunRef = useRef<string | null>(null);
  const loadVersionRef = useRef(0);
  const saveTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const savedTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const [saved, setSaved] = useState(false);
  const [loadAttempt, setLoadAttempt] = useState(0);
  const [persistenceError, setPersistenceError] = useState<{
    operation: "load" | "save" | "export";
    message: string;
  } | null>(null);

  useEffect(() => {
    annotationsRef.current = annotations;
  }, [annotations]);

  // Load saved annotations for this run.
  useEffect(() => {
    const version = ++loadVersionRef.current;
    loadedRunRef.current = null;
    dirtyRunRef.current = null;
    annotationsRef.current = {};
    setAnnotations({});
    setSaved(false);
    setAnnotationsLoaded(false);
    setSelected(new Set());
    setBulkResult(null);
    if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
    setPersistenceError(null);
    if (!runId) {
      setAnnotationsLoaded(true);
      return;
    }
    const read = async () => {
      const writing = decisionWrites.get(runId);
      if (writing) await writing.catch(() => undefined);
      const draft = pendingDecisions.get(runId);
      return draft === undefined
        ? {
            text: await reviewHistoryClient.annotations({ runId }),
            recovered: false,
            base: undefined,
          }
        : { text: draft.content, recovered: true, base: draft.base };
    };
    read()
      .then(({ text, recovered, base }) => {
        if (loadVersionRef.current !== version) return;
        try {
          const loaded = JSON.parse(text) as Annotations;
          if (!loaded || typeof loaded !== "object" || Array.isArray(loaded)) {
            throw new Error("annotations file is not a JSON object");
          }
          baseRef.current = base ?? { text };
          annotationsRef.current = loaded;
          setAnnotations(loaded);
          loadedRunRef.current = runId;
          setAnnotationsLoaded(true);
          setPersistenceError(
            recovered
              ? {
                  operation: "save",
                  message:
                    "Your decisions are retained in this window. Retry to save them.",
                }
              : null,
          );
        } catch (error) {
          setPersistenceError({
            operation: "load",
            message: error instanceof Error ? error.message : String(error),
          });
        }
      })
      .catch((error) => {
        if (loadVersionRef.current !== version) return;
        setPersistenceError({
          operation: "load",
          message: error instanceof Error ? error.message : String(error),
        });
      });
    return () => {
      if (loadVersionRef.current === version) loadVersionRef.current++;
      loadedRunRef.current = null;
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
      if (dirtyRunRef.current === runId) {
        enqueueSave(runId, annotationsRef.current, baseRef.current);
        dirtyRunRef.current = null;
      }
    };
  }, [runId, loadAttempt]);

  // Debounced, serialized persistence after a user edit.
  useEffect(() => {
    if (
      !runId ||
      loadedRunRef.current !== runId ||
      dirtyRunRef.current !== runId
    )
      return;
    if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    const snapshot = JSON.stringify(annotations);
    saveTimerRef.current = setTimeout(() => {
      const request = enqueueSave(runId, annotations, baseRef.current);
      request
        .then(() => {
          if (runId !== loadedRunRef.current) return;
          setPersistenceError(null);
          if (JSON.stringify(annotationsRef.current) === snapshot) {
            dirtyRunRef.current = null;
            setSaved(true);
            if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
            savedTimerRef.current = setTimeout(() => setSaved(false), 1200);
          }
        })
        .catch((error) => {
          if (runId === loadedRunRef.current) {
            setSaved(false);
            setPersistenceError({
              operation: "save",
              message: error instanceof Error ? error.message : String(error),
            });
          }
        });
    }, 600);
    return () => {
      if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
    };
  }, [annotations, runId]);

  useEffect(
    () => () => {
      if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
    },
    [],
  );

  // Stable for the memoized rows: they read only `runId`, refs and setters.
  const setVerdict = useCallback(
    (id: string, status: Verdict) => {
      if (runId && loadedRunRef.current !== runId) return;
      if (runId) dirtyRunRef.current = runId;
      setAnnotations((prev) => ({
        ...prev,
        [id]: {
          status: prev[id]?.status === status ? "" : status,
          note: prev[id]?.note ?? "",
        },
      }));
    },
    [runId],
  );
  const setNote = useCallback(
    (id: string, note: string) => {
      if (runId && loadedRunRef.current !== runId) return;
      if (runId) dirtyRunRef.current = runId;
      setAnnotations((prev) => ({
        ...prev,
        [id]: { status: prev[id]?.status ?? "", note },
      }));
    },
    [runId],
  );

  const toggleExpand = useCallback(
    (id: string) =>
      setExpanded((prev) => {
        const next = new Set(prev);
        next.has(id) ? next.delete(id) : next.add(id);
        return next;
      }),
    [],
  );
  const toggleSelected = useCallback((id: string) => {
    setBulkResult(null);
    setSelected((current) => {
      const next = new Set(current);
      next.has(id) ? next.delete(id) : next.add(id);
      return next;
    });
  }, []);

  const sorted = useMemo(
    () =>
      [...issues].sort(
        (a, b) => severityRank(a.severity) - severityRank(b.severity),
      ),
    [issues],
  );
  const hasUnrated = useMemo(
    () => issues.some((issue) => isUnrated(issue.severity)),
    [issues],
  );
  const severities = [
    "all",
    ...RATED_SEVERITIES,
    ...(hasUnrated ? ["unrated"] : []),
  ];
  // The unrated choice goes away with the last issue that needed it.
  const activeSeverity = severities.includes(severityFilter)
    ? severityFilter
    : "all";
  // What a search looks through, lowercased once per issue list rather than
  // once per issue on every keystroke.
  const haystacks = useMemo(
    () =>
      new Map(
        sorted.map((issue) => [
          issue,
          [issue.title, issue.body, issue.section, ...(issue.sources ?? [])]
            .filter(Boolean)
            .join(" ")
            .toLowerCase(),
        ]),
      ),
    [sorted],
  );
  const visible = useMemo(() => {
    const needle = issueSearch.trim().toLowerCase();
    return sorted.filter((issue) => {
      if (
        activeSeverity === "unrated"
          ? !isUnrated(issue.severity)
          : activeSeverity !== "all" && issue.severity !== activeSeverity
      )
        return false;
      const verdict = annotations[issue.id]?.status ?? "";
      if (verdictFilter === "unreviewed" && verdict) return false;
      if (
        verdictFilter !== "all" &&
        verdictFilter !== "unreviewed" &&
        verdict !== verdictFilter
      )
        return false;
      return !needle || haystacks.get(issue)!.includes(needle);
    });
  }, [
    activeSeverity,
    annotations,
    haystacks,
    issueSearch,
    sorted,
    verdictFilter,
  ]);

  const counts = useMemo(() => {
    const c: Record<Verdict, number> = { accept: 0, reject: 0, done: 0, "": 0 };
    for (const i of issues) c[annotations[i.id]?.status ?? ""]++;
    return c;
  }, [issues, annotations]);

  const exportDecisions = async () => {
    const md =
      "# Finding decisions\n\n" +
      sorted
        .map((i, n) => {
          const note = annotations[i.id]?.note?.trim();
          const status = annotations[i.id]?.status || "unreviewed";
          const evidence = i.evidence?.length
            ? `\n\n**Evidence:** ${i.evidence.map(evidenceCitation).join("; ")}`
            : "";
          return `## ${n + 1}. ${i.title}${i.severity ? ` _(${i.severity})_` : ""}\n\n**Decision:** ${status}\n\n${i.body}${evidence}${note ? `\n\n> **Rationale:** ${note}` : ""}`;
        })
        .join("\n\n");
    try {
      // The backend runs the native save dialog and writes only to the
      // user-chosen path; the webview never supplies a filesystem path.
      await reportExportClient.saveText({
        content: md,
        suggestedName: "finding-decisions.md",
      });
    } catch (error) {
      setPersistenceError({
        operation: "export",
        message: error instanceof Error ? error.message : String(error),
      });
    }
  };

  const retryPersistence = () => {
    if (!runId || !persistenceError) return;
    if (persistenceError.operation === "load") {
      setLoadAttempt((attempt) => attempt + 1);
      return;
    }
    if (persistenceError.operation === "save") {
      const snapshot = JSON.stringify(annotationsRef.current);
      const request = enqueueSave(
        runId,
        annotationsRef.current,
        baseRef.current,
      );
      request
        .then(() => {
          if (runId !== loadedRunRef.current) return;
          setPersistenceError(null);
          if (JSON.stringify(annotationsRef.current) === snapshot) {
            dirtyRunRef.current = null;
            setSaved(true);
            if (savedTimerRef.current) clearTimeout(savedTimerRef.current);
            savedTimerRef.current = setTimeout(() => setSaved(false), 1200);
          }
        })
        .catch((error) => {
          if (runId === loadedRunRef.current) {
            setPersistenceError({
              operation: "save",
              message: error instanceof Error ? error.message : String(error),
            });
          }
        });
    }
  };

  // A selection survives a filter change, but a decision only ever reaches the
  // issues the researcher can see.
  const selectedVisible = visible.filter((issue) => selected.has(issue.id));
  const selectedHidden = selected.size - selectedVisible.length;

  const applyBulkDecision = () => {
    const rationale = bulkRationale.trim();
    if (!annotationsLoaded || selectedVisible.length === 0 || !rationale)
      return;
    const next = { ...annotations };
    let changed = 0;
    for (const { id } of selectedVisible) {
      const previous = annotations[id];
      const note = withRationale(previous?.note, rationale);
      if (previous?.status === bulkVerdict && previous.note === note) continue;
      next[id] = { status: bulkVerdict, note };
      changed += 1;
    }
    if (runId && changed > 0) dirtyRunRef.current = runId;
    if (changed > 0) setAnnotations(next);
    setBulkResult(
      [
        changed > 0
          ? `Decision applied to ${issueCount(changed)}.`
          : "No findings changed.",
        ...(selectedHidden > 0
          ? [`${issueCount(selectedHidden)} hidden by filters left unchanged.`]
          : []),
      ].join(" "),
    );
    setSelected(new Set());
    setBulkRationale("");
  };

  const canOpenEvidence = (evidence: IssueEvidence) =>
    opensEvidence(evidence, onOpenEvidence, pagesUnavailable);
  // Runs after the menu hands focus back to the card.
  const focusLater = (find: () => HTMLElement | null | undefined) =>
    requestAnimationFrame(() => find()?.focus());
  const cardOf = (id: string) =>
    Array.from(
      root.current?.querySelectorAll<HTMLElement>("[data-review-issue]") ?? [],
    ).find((item) => item.dataset.reviewIssue === id);

  // One menu for every card. Inside a selection of several findings it
  // offers the selection's decision, which still asks for a rationale.
  const findingMenu = useContextMenu<Issue>();
  const findingActions = (issue: Issue): FindingMenuActions => {
    const loading = annotationsLoaded ? undefined : "Loading decisions…";
    if (selected.has(issue.id) && selectedVisible.length > 1) {
      const count = issueCount(selectedVisible.length);
      return {
        decisions: (["accept", "reject", "done"] as const).map((verdict) => ({
          label: BULK_LABELS[verdict](count),
          run: () => {
            setBulkResult(null);
            setBulkVerdict(verdict);
            focusLater(() =>
              root.current?.querySelector<HTMLElement>(
                "[aria-label='Bulk decision rationale']",
              ),
            );
          },
        })),
        decisionsBlocked: loading,
        markdown: selectedVisible.map(findingMarkdown).join("\n\n"),
        count: selectedVisible.length,
      };
    }
    const evidence = issue.evidence ?? [];
    const cited = evidence.findIndex(canOpenEvidence);
    const status = annotations[issue.id]?.status ?? "";
    return {
      viewEvidence:
        cited >= 0 && onOpenEvidence
          ? {
              description: evidenceLabel(evidence[cited], cited),
              run: () => onOpenEvidence(evidence[cited]),
            }
          : undefined,
      decisions: (["accept", "reject", "done"] as const).map((verdict) => ({
        label: VERDICT_LABELS[verdict],
        checked: status === verdict,
        run: () => setVerdict(issue.id, verdict),
      })),
      decisionsBlocked: loading,
      note: annotationsLoaded
        ? {
            hasNote: Boolean(annotations[issue.id]?.note?.trim()),
            run: () => {
              setExpanded((old) => new Set([...old, issue.id]));
              focusLater(() =>
                cardOf(issue.id)?.querySelector<HTMLElement>(
                  "[data-finding-note]",
                ),
              );
            },
          }
        : undefined,
      markdown: findingMarkdown(issue),
      quotes: evidence.filter((item) => item.quote).map(evidenceCitation),
    };
  };

  return (
    <div ref={root} className="max-w-4xl mx-auto p-6">
      {/* Filters, export and save errors stay in view while the list scrolls. */}
      <div className="sticky top-0 z-10 -mx-6 mb-2 bg-white/95 px-6 py-2 backdrop-blur dark:bg-gray-950/95">
        <div className="flex items-center gap-2 flex-wrap">
          <h2 className="text-lg font-semibold text-gray-900 dark:text-gray-100">
            Findings ({issues.length})
          </h2>
          <div className="flex items-center gap-1 ml-2">
            {severities.map((s) => (
              <button
                key={s}
                onClick={() => setSeverityFilter(s)}
                aria-pressed={activeSeverity === s}
                className={`px-2 py-0.5 rounded text-ui-label capitalize transition-colors ${
                  activeSeverity === s
                    ? "ui-selected"
                    : "text-gray-500 hover:text-gray-800 dark:text-gray-400 dark:hover:text-gray-100"
                }`}
              >
                {s}
              </button>
            ))}
          </div>
          <select
            aria-label="Filter by decision"
            value={verdictFilter}
            onChange={(event) => setVerdictFilter(event.target.value)}
            className="rounded border border-gray-300 bg-white px-2 py-1 text-ui-label dark:border-gray-700 dark:bg-gray-900"
          >
            <option value="all">All decisions</option>
            <option value="unreviewed">Unreviewed ({counts[""]})</option>
            <option value="accept">Accepted</option>
            <option value="reject">Rejected</option>
            <option value="done">Done</option>
          </select>
          <input
            aria-label="Search findings"
            value={issueSearch}
            onChange={(event) => setIssueSearch(event.target.value)}
            placeholder="Search title, text, reviewer…"
            className="min-w-48 rounded border border-gray-300 bg-white px-2 py-1 text-ui-label dark:border-gray-700 dark:bg-gray-900"
          />
          <div className="ml-auto flex items-center gap-3 text-xs text-gray-500 dark:text-gray-400">
            {counts.accept > 0 && (
              <span className="text-success">{counts.accept} accepted</span>
            )}
            {counts.reject > 0 && (
              <span className="text-danger">{counts.reject} rejected</span>
            )}
            {saved && (
              <span className="text-gray-500 dark:text-gray-400">saved ✓</span>
            )}
            {!annotationsLoaded && (
              <span role="status">Loading decisions…</span>
            )}
            <button
              onClick={exportDecisions}
              disabled={
                !exportEnabled || !annotationsLoaded || issues.length === 0
              }
              className="px-2 py-1 rounded border border-gray-300 dark:border-gray-600 hover:bg-gray-50 dark:hover:bg-gray-800 disabled:opacity-40 disabled:cursor-not-allowed"
            >
              Export all decisions
            </button>
          </div>
        </div>

        {bulkResult && (
          <p
            role="status"
            className="mt-2 text-xs text-gray-600 dark:text-gray-300"
          >
            {bulkResult}
          </p>
        )}

        {persistenceError && (
          <div
            role="alert"
            className="mt-2 rounded border border-danger bg-danger-soft p-3 text-xs text-danger"
          >
            <span className="font-medium">
              {persistenceError.operation === "export"
                ? "Decision export failed:"
                : `Annotation ${persistenceError.operation} failed:`}
            </span>{" "}
            {persistenceError.message}
            {persistenceError.operation !== "export" && (
              <button
                type="button"
                onClick={retryPersistence}
                className="ml-2 rounded border border-danger px-2 py-0.5 hover:bg-danger-soft"
              >
                Retry
              </button>
            )}
            {runId && persistenceError.operation === "save" && (
              <button
                type="button"
                className="ml-2 underline"
                onClick={async () => {
                  if (
                    !(await confirmDialog(
                      "Discard unsaved decisions and notes on this report?",
                      {
                        confirmLabel: "Discard and reload",
                        destructive: true,
                      },
                    )) ||
                    loadedRunRef.current !== runId
                  )
                    return;
                  if (saveTimerRef.current) clearTimeout(saveTimerRef.current);
                  dirtyRunRef.current = null;
                  if (pendingDecisions.get(runId)?.base === baseRef.current)
                    pendingDecisions.delete(runId);
                  setLoadAttempt((attempt) => attempt + 1);
                }}
              >
                Reload saved decisions
              </button>
            )}
            <ReportIssueLink />
          </div>
        )}
      </div>

      <div className="space-y-1.5">
        {visible.map((issue) => (
          <IssueRow
            key={issue.id}
            issue={issue}
            annotation={annotations[issue.id]}
            isOpen={expanded.has(issue.id)}
            isSelected={selected.has(issue.id)}
            isCurrent={issue.id === initialFindingId}
            annotationsLoaded={annotationsLoaded}
            pagesUnavailable={pagesUnavailable}
            onOpenEvidence={onOpenEvidence}
            onVerdict={setVerdict}
            onNote={setNote}
            onToggleExpand={toggleExpand}
            onToggleSelected={toggleSelected}
            onContextMenu={findingMenu.onContextMenu}
            onMenuKey={findingMenu.onMenuKey}
          />
        ))}
        {visible.length === 0 && (
          <p className="text-sm text-gray-500 dark:text-gray-400 px-2">
            No findings match these filters.
          </p>
        )}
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

      {/* Pinned to the bottom so it appears in view wherever the issue was
          selected, without shifting the rows above it. */}
      {selected.size > 0 && (
        <div
          role="group"
          aria-label="Decision for selected findings"
          className="sticky bottom-0 z-10 mt-4 flex flex-wrap items-center gap-2 rounded-lg border border-gray-200 bg-gray-50 p-3 text-xs shadow-md dark:border-gray-800 dark:bg-gray-900"
        >
          <span className="font-medium">
            {selectedVisible.length} selected
            {selectedHidden > 0 && `, ${selectedHidden} hidden by filters`}
          </span>
          <select
            aria-label="Bulk decision"
            value={bulkVerdict}
            onChange={(event) =>
              setBulkVerdict(event.target.value as Exclude<Verdict, "">)
            }
            className="rounded border border-gray-300 bg-white px-2 py-1 dark:border-gray-700 dark:bg-gray-900"
          >
            <option value="accept">Accept</option>
            <option value="reject">Reject</option>
            <option value="done">Done</option>
          </select>
          <textarea
            rows={2}
            aria-label="Bulk decision rationale"
            value={bulkRationale}
            onChange={(event) => setBulkRationale(event.target.value)}
            placeholder="Required rationale"
            className="min-w-56 flex-1 rounded border border-gray-300 bg-white px-2 py-1 dark:border-gray-700 dark:bg-gray-900"
          />
          <button
            onClick={applyBulkDecision}
            disabled={
              !bulkRationale.trim() ||
              !annotationsLoaded ||
              selectedVisible.length === 0
            }
            className="ui-button ui-button--primary ui-button--sm"
          >
            Apply decision
          </button>
          <button
            onClick={() => setSelected(new Set())}
            className="px-2 py-1 text-gray-500"
          >
            Clear
          </button>
        </div>
      )}
      {!runId && (
        <p className="text-ui-meta text-gray-500 dark:text-gray-400 mt-4">
          Annotations aren't saved for this view (no saved report).
        </p>
      )}
    </div>
  );
}
