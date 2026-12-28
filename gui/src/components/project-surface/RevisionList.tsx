// The project owns decisions across reviews. Report cards also offer these
// actions but keep their own report notes separate from the revision note.
import {
  useEffect,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import { Icon } from "../../ui/icons";
import Checkbox from "../../ui/Checkbox";
import { moveFocusInList } from "../../ui/listKeys";
import SeverityLabel from "../report-viewer/SeverityLabel";
import "./RevisionList.css";
import { useOpenHistoryRun } from "../../hooks/app/historyRunOpener";
import { FindingEvidence } from "../report-viewer/FindingEvidence";
import type { RevisionListState } from "../../hooks/useRevisionList";
import {
  revisionKey,
  revisionState,
  type Revision,
} from "../../lib/project-overview/revisions";
import { router } from "../../lib/router";
import { severityRank } from "../../lib/issues";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import TextField from "../../ui/TextField";
import { dateLabel } from "../../lib/time";
import CompactMarkdown, {
  InlineMathText,
} from "../report-viewer/CompactMarkdown";

const labels = {
  new: "Findings",
  planned: "Revision list",
  addressed: "Addressed",
  dismissed: "Dismissed",
};
const EMPTY: Record<keyof typeof labels, string> = {
  new: "No new findings.",
  planned: "No revisions planned yet.",
  addressed: "No addressed findings yet.",
  dismissed: "No dismissed findings.",
};
export function RevisionNotice({
  list,
  className,
}: {
  list: RevisionListState;
  className?: string;
}) {
  const warnings =
    list.data?.ledgers.flatMap((ledger) => ledger.warnings) ?? [];
  const untracked = list.data?.warnings ?? [];
  if (!list.error && !warnings.length && !untracked.length) return null;
  return (
    <div className={`space-y-2 ${className ?? ""}`}>
      {list.error && (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={list.refresh}>
              Reload reviews
            </Button>
          }
        >
          {list.error}
        </Notice>
      )}
      {untracked.length > 0 && (
        <Notice
          tone="warning"
          role="status"
          title="Couldn't add new findings to the revision list."
          action={
            <Button size="sm" onClick={list.refresh}>
              Retry
            </Button>
          }
        >
          {untracked.join(" ")}
        </Notice>
      )}
      {warnings.length > 0 && (
        <details className="text-xs text-ink-muted">
          <summary>Some findings may be missing</summary>
          {warnings.map((w, i) => (
            <p key={i}>{w}</p>
          ))}
        </details>
      )}
    </div>
  );
}

type Group = keyof typeof labels;

const states: Record<Group, string> = {
  new: "New",
  planned: "Planned",
  addressed: "Addressed",
  dismissed: "Dismissed",
};

/** Each occurrence keeps the link, report note and evidence from that review.
 * Only the revision note belongs to the whole project finding. */
function RevisionDetails({
  item,
  list,
  onDismiss,
}: {
  item: Revision;
  list: RevisionListState;
  onDismiss?: () => void;
}) {
  const { issue, source } = item;
  const draft = list.drafts[revisionKey(item)];
  const projectId = list.data?.workspaceId;
  const openRun = useOpenHistoryRun();
  const inHistory = list.data?.history ?? new Set<string>();
  return (
    <div className="revision-details space-y-3">
      <div className="report-content issue-body !max-w-none !p-0 text-sm">
        <CompactMarkdown markdown={source.body} />
      </div>
      {[...issue.occurrences].reverse().map((o) => (
        <div className="text-xs" key={o.key}>
          {inHistory.has(o.run_id) ? (
            <Button
              variant="link"
              size="sm"
              align="start"
              className="revision-original"
              onClick={() =>
                void router.navigate({
                  page: "history",
                  runId: o.run_id,
                  findingId: o.issue_id,
                  projectId,
                })
              }
            >
              Open finding · {o.input_name} · {dateLabel(o.observed_at)}
            </Button>
          ) : (
            <p className="text-ink-muted">
              Report moved to Trash or deleted · {o.input_name} ·{" "}
              {dateLabel(o.observed_at)}
            </p>
          )}
          <FindingEvidence
            issue={{
              ...o,
              id: o.issue_id,
              evidence: o.evidence.map((e) => ({
                ...e,
                lineStart: e.line_start,
                lineEnd: e.line_end,
                sourcePath: e.source_path,
                artifactPath: e.artifact_path,
                nodeId: e.node_id,
                assetId: e.asset_id,
              })),
            }}
            pagesUnavailable={false}
            onOpenEvidence={
              inHistory.has(o.run_id)
                ? (e) =>
                    openRun(o.run_id, {
                      page: e.page,
                      relPath: e.artifactPath,
                      line: e.lineStart,
                    })
                : undefined
            }
          />
          {o.annotation_note && (
            <p className="mt-1 text-ink-muted">
              Report note · {o.annotation_note}
            </p>
          )}
        </div>
      ))}
      <TextField
        multiline
        label="Revision note"
        aria-label={`Revision note for ${issue.title}`}
        placeholder="Add a revision note…"
        value={draft ?? issue.note}
        readOnly={list.busy}
        onChange={(event) => list.setDraft(item, event.target.value)}
      />
      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          disabled={list.busy || draft === undefined || draft === issue.note}
          onClick={() =>
            void list.update(
              item,
              issue.decision_updated ? issue.status : "automatic",
              draft,
            )
          }
        >
          Save note
        </Button>
        {onDismiss && (
          <Button
            size="sm"
            variant="quiet"
            disabled={list.busy}
            onClick={onDismiss}
          >
            Dismiss
          </Button>
        )}
        {projectId && (
          <>
            <Button
              size="sm"
              disabled={list.busy}
              onClick={() => void list.start([item], true)}
            >
              Discuss
            </Button>
            <Button
              size="sm"
              disabled={list.busy}
              onClick={() => void list.start([item])}
            >
              Propose a revision
            </Button>
          </>
        )}
      </div>
      {projectId && (
        <p className="text-ui-meta text-ink-muted">
          Discuss and Propose a revision open a draft with the saved note. You
          decide when to send it.
        </p>
      )}
    </div>
  );
}

interface Selection {
  checked: boolean;
  disabled: boolean;
  change: (checked: boolean) => void;
}

function RevisionRow({
  item,
  list,
  selection,
  decide,
}: {
  item: Revision;
  list: RevisionListState;
  selection?: Selection;
  decide: (status: string) => void;
}) {
  const { issue, source } = item;
  const state = revisionState(item);
  const [expanded, setExpanded] = useState(false);
  const titleId = useId();
  const detailsId = useId();
  const draft = list.drafts[revisionKey(item)];
  const dirty = draft !== undefined && draft !== issue.note;
  const reported = issue.status === "regressed";
  const available = list.data?.history.has(source.run_id);
  return (
    <article
      className="revision-row"
      aria-labelledby={titleId}
      data-selected={selection?.checked || undefined}
    >
      <div className="revision-line">
        {selection && (
          <Checkbox
            hideLabel
            label={`Select ${issue.title}`}
            checked={selection.checked}
            disabled={selection.disabled}
            onChange={selection.change}
          />
        )}
        <Button
          variant="quiet"
          align="start"
          className="revision-toggle"
          data-revision-toggle
          data-label={issue.title}
          aria-expanded={expanded}
          aria-controls={expanded ? detailsId : undefined}
          onClick={() => setExpanded(!expanded)}
        >
          <Icon name="chevron-right" className="revision-chevron" size="sm" />
          <span className="revision-severity">
            <SeverityLabel severity={issue.severity} />
          </span>
          <span className="revision-heading">
            <span id={titleId} className="revision-title">
              <InlineMathText text={issue.title} />
            </span>
            <span className="revision-source">
              {source.input_name} · {issue.occurrences.length}{" "}
              {issue.occurrences.length === 1 ? "review" : "reviews"}
              {issue.section && " · " + issue.section}
              {!available && " · Report unavailable"}
              {dirty && <span className="text-warning"> · Unsaved note</span>}
            </span>
          </span>
          <span className={`revision-state ${reported ? "text-warning" : ""}`}>
            {reported ? "Reported again" : states[state]}
          </span>
        </Button>
        {!selection && (
          <Button
            size="sm"
            data-revision-action
            aria-describedby={titleId}
            disabled={list.busy}
            onClick={() => decide(state === "planned" ? "addressed" : "open")}
          >
            {state === "new"
              ? "Add to revision list"
              : state === "planned"
                ? "Mark addressed"
                : "Reopen"}
          </Button>
        )}
      </div>
      {expanded && (
        <div id={detailsId}>
          <RevisionDetails
            list={list}
            item={item}
            onDismiss={
              !selection && (state === "new" || state === "planned")
                ? () => decide("dismissed")
                : undefined
            }
          />
        </div>
      )}
    </article>
  );
}

const BATCH_LIMIT = 60;
export default function RevisionList({
  list,
  documentId,
  onSelectingChange,
  startReview,
}: {
  list: RevisionListState;
  documentId: string;
  onSelectingChange?: (selecting: boolean) => void;
  startReview?: ReactNode;
}) {
  const [query, setQuery] = useState("");
  const items = list.items.filter(
    (item) => !documentId || item.paperId === documentId,
  );
  const groups: Record<Group, Revision[]> = {
    new: [],
    planned: [],
    addressed: [],
    dismissed: [],
  };
  for (const item of items) groups[revisionState(item)].push(item);
  const [active, setFilter] = useState<Group>(
    groups.planned.length ? "planned" : "new",
  );
  const [limit, setLimit] = useState(BATCH_LIMIT);
  const filtered = groups[active]
    .filter(({ issue, source }) =>
      [issue.title, issue.section, issue.note, source.input_name, source.body]
        .join(" ")
        .toLowerCase()
        .includes(query.trim().toLowerCase()),
    )
    .sort(
      (a, b) => severityRank(a.issue.severity) - severityRank(b.issue.severity),
    );
  const visible = filtered.slice(0, limit);
  // A null selection means normal triage. Only checked, still visible revisions
  // can enter a conversation. Never include rows hidden by a filter or refresh.
  const [picks, setPicks] = useState<Set<string> | null>(null);
  const selected = visible.filter((item) => picks?.has(revisionKey(item)));
  const canSelect =
    active === "planned" && !!list.data?.workspaceId && items.length > 0;
  const selecting = canSelect && picks !== null;
  useEffect(() => {
    if (!selecting) return;
    onSelectingChange?.(true);
    return () => onSelectingChange?.(false);
  }, [selecting, onSelectingChange]);
  const setSearch = (value: string) => {
    setQuery(value);
    setLimit(BATCH_LIMIT);
    if (selecting) setPicks(new Set());
  };
  const search = useRef<HTMLInputElement>(null);
  const rows = useRef<HTMLDivElement>(null);
  const next = useRef<{ index: number; key: string } | null>(null);
  // Keep the next decision under the keyboard when a row moves to another
  // group. A delayed save must never take focus back from a user who moved on.
  useLayoutEffect(() => {
    const pending = next.current;
    if (!pending || list.busy) return;
    next.current = null;
    if (document.activeElement !== document.body) return;
    const buttons = rows.current?.querySelectorAll<HTMLButtonElement>(
      "[data-revision-action]",
    );
    const same = visible.findIndex((item) => revisionKey(item) === pending.key);
    const index = same < 0 ? Math.min(pending.index, visible.length - 1) : same;
    (buttons?.[index] ?? search.current)?.focus();
  });
  if (!items.length) return null;
  return (
    <section aria-label="Revisions" className="project-revisions space-y-3">
      <div
        className="flex flex-wrap items-center gap-1"
        role="group"
        aria-label="Finding status"
      >
        {(Object.keys(labels) as Group[]).map((id) => (
          <Button
            key={id}
            size="sm"
            variant="quiet"
            aria-pressed={active === id}
            className={active === id ? "ui-selected font-medium" : ""}
            onClick={() => {
              setFilter(id);
              setQuery("");
              setLimit(BATCH_LIMIT);
              setPicks(null);
            }}
          >
            {labels[id]}{" "}
            <span className="tabular-nums">{groups[id].length}</span>
          </Button>
        ))}
      </div>
      <div
        className="flex flex-wrap items-center gap-2"
        role="group"
        aria-label="Finding controls"
      >
        <TextField
          ref={search}
          hideLabel
          label="Search findings"
          type="search"
          value={query}
          onChange={(event) => setSearch(event.target.value)}
          className="min-w-0 flex-[1_1_9rem]"
          placeholder="Search findings…"
        />
        {canSelect && (selecting || visible.length > 0) && (
          <Button
            aria-pressed={selecting}
            onClick={() => setPicks(selecting ? null : new Set())}
          >
            {selecting ? "Cancel selection" : "Select revisions"}
          </Button>
        )}
        {startReview}
      </div>
      {selecting && (
        <div className="space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <Button
              size="sm"
              variant="link"
              disabled={!visible.length}
              onClick={() =>
                setPicks(
                  new Set(visible.slice(0, BATCH_LIMIT).map(revisionKey)),
                )
              }
            >
              {visible.length > BATCH_LIMIT
                ? "Select first 60"
                : "Select all shown"}
            </Button>
            {selected.length > 0 && (
              <Button
                size="sm"
                variant="quiet"
                onClick={() => setPicks(new Set())}
              >
                Clear selection
              </Button>
            )}
            <Button
              variant="primary"
              className="ml-auto"
              disabled={list.busy || !selected.length}
              onClick={() => void list.start(selected)}
            >
              Work through these revisions ({selected.length})
            </Button>
          </div>
          <p role="status" className="text-ui-meta text-ink-muted">
            {selected.length === BATCH_LIMIT
              ? "60 selected, the limit for one conversation. "
              : ""}
            Only checked revisions and their saved notes go into a draft for you
            to send.
          </p>
        </div>
      )}
      <div
        ref={rows}
        className="revision-rows"
        onKeyDown={(event) => {
          if (!(event.target instanceof HTMLElement)) return;
          if (event.target.matches("[data-revision-toggle]"))
            moveFocusInList(event, "[data-revision-toggle]");
          if (event.target.matches("[data-revision-action]"))
            moveFocusInList(event, "[data-revision-action]");
        }}
      >
        {visible.map((item, index) => {
          const key = revisionKey(item);
          const checked = !!picks?.has(key);
          return (
            <RevisionRow
              key={key}
              item={item}
              list={list}
              selection={
                selecting
                  ? {
                      checked,
                      disabled: !checked && selected.length >= BATCH_LIMIT,
                      change: (value) => {
                        const ids = new Set(selected.map(revisionKey));
                        if (value) ids.add(key);
                        else ids.delete(key);
                        setPicks(ids);
                      },
                    }
                  : undefined
              }
              decide={(status) => {
                if (rows.current?.contains(document.activeElement))
                  next.current = { index, key };
                void list.update(item, status, list.drafts[key]);
              }}
            />
          );
        })}
      </div>
      {visible.length < filtered.length && (
        <Button size="sm" onClick={() => setLimit((n) => n + BATCH_LIMIT)}>
          Show more findings ({filtered.length - visible.length} remaining)
        </Button>
      )}
      {!visible.length &&
        (query ? (
          <EmptyState
            title="No matches."
            action={
              <Button
                size="sm"
                onClick={() => {
                  setSearch("");
                  search.current?.focus();
                }}
              >
                Clear search
              </Button>
            }
          />
        ) : (
          <EmptyState
            title={EMPTY[active]}
            description={
              active === "planned"
                ? "Choose Add to revision list under Findings."
                : undefined
            }
          />
        ))}
    </section>
  );
}
