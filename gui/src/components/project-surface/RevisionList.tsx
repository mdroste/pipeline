// The project owns decisions across reviews. Report cards also offer these
// actions but keep their own report notes separate from the revision note.
import { useState } from "react";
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

export function RevisionActions({
  item,
  list,
  note,
}: {
  item: Revision;
  note?: string;
  list: RevisionListState;
}) {
  const state = revisionState(item);
  const { busy, update, start } = list;
  return (
    <div className="flex flex-wrap items-center gap-2">
      {state !== "planned" && (
        <Button
          size="sm"
          disabled={busy}
          onClick={() => void update(item, "open", note)}
        >
          {state === "new" ? "Add to revision list" : "Reopen"}
        </Button>
      )}
      {state === "planned" && (
        <Button
          size="sm"
          disabled={busy}
          onClick={() => void update(item, "addressed", note)}
        >
          Mark addressed
        </Button>
      )}
      {list.data?.workspaceId && (
        <>
          <Button
            size="sm"
            disabled={busy}
            onClick={() => void start([item], true)}
          >
            Discuss
          </Button>
          <Button size="sm" disabled={busy} onClick={() => void start([item])}>
            Propose a revision
          </Button>
        </>
      )}
      {(state === "planned" || state === "new") && (
        <Button
          size="sm"
          disabled={busy}
          onClick={() => void update(item, "dismissed", note)}
        >
          Dismiss
        </Button>
      )}
    </div>
  );
}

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

function RevisionCard({
  item,
  list,
}: {
  item: Revision;
  list: RevisionListState;
}) {
  const { issue, source } = item;
  const [expanded, setExpanded] = useState(false);
  const draft = list.drafts[revisionKey(item)];
  const projectId = list.data?.workspaceId;
  const openRun = useOpenHistoryRun();
  // Only a report still in history opens; one moved to Trash keeps its place.
  const inHistory = list.data?.history ?? new Set<string>();
  return (
    <article className="space-y-3 rounded-xl border border-line bg-surface p-4">
      <details
        className="group"
        onToggle={(e) => setExpanded(e.currentTarget.open)}
      >
        <summary className="cursor-pointer text-sm font-medium">
          <span className="mr-2 text-ui-meta uppercase text-ink-muted">
            {issue.severity}
          </span>
          <InlineMathText text={issue.title} />
          <span className="mt-1 block text-ui-meta font-normal text-ink-muted">
            {issue.status === "regressed" && "Reported again · "}
            {source.input_name} · {issue.occurrences.length}{" "}
            {issue.occurrences.length === 1 ? "review" : "reviews"}
            {issue.section && " · " + issue.section}
          </span>
        </summary>
        {expanded && (
          <div className="mt-3 space-y-3 border-t border-line pt-3">
            <div className="report-content issue-body !max-w-none !p-0 text-sm">
              <CompactMarkdown markdown={source.body} />
            </div>
            {[...issue.occurrences].reverse().map((o) => (
              <div className="text-xs" key={o.key}>
                {inHistory.has(o.run_id) ? (
                  <button
                    className="text-left underline"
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
                  </button>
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
              hideLabel
              label={`Revision note for ${issue.title}`}
              placeholder="Add a revision note…"
              value={draft ?? issue.note}
              onChange={(e) => list.setDraft(item, e.target.value)}
            />
            <Button
              size="sm"
              disabled={
                list.busy || draft === undefined || draft === issue.note
              }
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
          </div>
        )}
      </details>
      {issue.note && (
        <p className="whitespace-pre-wrap text-xs text-ink-muted">
          {issue.note}
        </p>
      )}
      <RevisionActions item={item} list={list} note={draft} />
    </article>
  );
}

export default function RevisionList({
  list,
  documentId,
}: {
  list: RevisionListState;
  documentId: string;
}) {
  const [query, setQuery] = useState("");
  const items = list.items.filter(
    (item) => !documentId || item.paperId === documentId,
  );
  const groups = {
    new: [] as Revision[],
    planned: [] as Revision[],
    addressed: [] as Revision[],
    dismissed: [] as Revision[],
  };
  for (const item of items) groups[revisionState(item)].push(item);
  const [active, setFilter] = useState<keyof typeof labels>(
    groups.planned.length ? "planned" : "new",
  );
  const [limit, setLimit] = useState(60);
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
  if (!items.length) return null;
  return (
    <section aria-label="Revisions" className="space-y-3">
      <div className="flex flex-wrap items-center gap-1">
        {(Object.keys(labels) as (keyof typeof labels)[]).map((id) => (
          <button
            key={id}
            aria-pressed={active === id}
            className={`rounded-md px-3 py-2 text-sm ${active === id ? "ui-selected font-medium" : "text-ink-muted hover:bg-sunken"}`}
            onClick={() => {
              setFilter(id);
              setQuery("");
              setLimit(60);
            }}
          >
            {labels[id]}{" "}
            <span className="ml-1 tabular-nums">{groups[id].length}</span>
          </button>
        ))}
      </div>
      <div className="flex flex-wrap items-center gap-3">
        <TextField
          hideLabel
          label="Search findings"
          type="search"
          value={query}
          onChange={(e) => {
            setQuery(e.target.value);
            setLimit(60);
          }}
          className="min-w-0 flex-1"
          placeholder="Search findings…"
        />
        {active === "planned" &&
          visible.length > 0 &&
          list.data?.workspaceId && (
            <Button
              variant="primary"
              disabled={list.busy || visible.length > 60}
              onClick={() => void list.start(visible)}
            >
              Work through these revisions ({visible.length})
            </Button>
          )}
      </div>
      <p className="text-xs text-ink-muted">
        {active === "new"
          ? "Add findings you want to address to your revision list. Matching findings stay together across drafts."
          : active === "planned" && visible.length > 60
            ? "Narrow the search to work through up to 60 revisions at once."
            : active === "planned"
              ? "Work through the visible revisions in a new conversation. Mark each one addressed after checking the change."
              : "Reopen a finding to put it back on your revision list."}{" "}
        Discuss and Propose a revision open a draft for you to send.
      </p>
      {visible.map((item) => (
        <RevisionCard key={revisionKey(item)} item={item} list={list} />
      ))}
      {visible.length < filtered.length && (
        <Button size="sm" onClick={() => setLimit((n) => n + 60)}>
          Show more findings ({filtered.length - visible.length} remaining)
        </Button>
      )}
      {!visible.length &&
        (query ? (
          <EmptyState
            title="No matches."
            action={
              <Button size="sm" onClick={() => setQuery("")}>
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
