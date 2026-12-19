import { useEffect, useMemo, useState } from "react";
import { Icon, type IconName } from "../../../ui/icons";
import useProjectMap from "../../../hooks/useProjectMap";
import { useProjectEnvironment } from "../../../lib/projectEnvironment";
import { projectMapClient } from "../../../lib/project-map/client";
import {
  JOURNAL_FILTERS,
  journalDays,
  journalDecisions,
  journalEntries,
  journalOpen,
  type JournalDay,
  type JournalEntry,
  type JournalFilter,
  type JournalInput,
} from "../../../lib/project-map/journal";
import type { HistoryCommit } from "../../../lib/project-map/types";
import type { OverviewAction } from "../../../lib/project-overview/types";
import type { ProjectHome } from "../../../lib/projectTypes";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import SessionNoteDialog from "./SessionNoteDialog";
import "./ProjectMap.css";
import "./ProjectTools.css";
import Button from "../../../ui/Button";
import EmptyState from "../../../ui/EmptyState";
import Notice from "../../../ui/Notice";
import SegmentedControl from "../../../ui/SegmentedControl";
import Skeleton from "../../../ui/Skeleton";

const KIND_ICON: Record<JournalEntry["kind"], IconName> = {
  commit: "history",
  run: "play",
  version: "manuscript",
  edit: "review",
  decision: "check",
  conversation: "assistant",
};

/** Git's commits, a page at a time, newest first. */
function useCommits(
  workspaceId: string,
  root: string | null,
  active: boolean,
  stamp: unknown,
) {
  const { signals: sample } = useProjectEnvironment();
  const [state, setState] = useState<{
    commits: HistoryCommit[];
    more: boolean;
    repository: boolean | null;
    loading: boolean;
    error: string | null;
  }>({
    commits: [],
    more: false,
    repository: null,
    loading: false,
    error: null,
  });
  const load = (skip: number, live = () => true) => {
    setState((old) => ({ ...old, loading: true, error: null }));
    projectMapClient
      .history(workspaceId, skip)
      .then((page) => {
        if (!live()) return;
        setState((old) => ({
          commits: skip ? [...old.commits, ...page.commits] : page.commits,
          more: page.more,
          repository: page.repository,
          loading: false,
          error: null,
        }));
      })
      .catch((cause: unknown) => {
        if (live())
          setState((old) => ({
            ...old,
            loading: false,
            error: workbenchErrorMessage(cause),
          }));
      });
  };
  const enabled = active && Boolean(root) && !sample;
  useEffect(() => {
    if (!enabled) return;
    let live = true;
    load(0, () => live);
    return () => {
      live = false;
    };
  }, [enabled, workspaceId, root, stamp]);
  return {
    ...state,
    older: () => load(state.commits.length),
    retry: () => load(0),
  };
}

/**
 * The project's journal: what happened, by day, read from Git and Pipeline's
 * records, with the decisions kept and what is still open beside it.
 */
export default function ProjectJournal({
  workspaceId,
  root,
  data,
  sessions,
  stamp,
  active,
  onAction,
}: {
  workspaceId: string;
  root: string | null;
  data: ProjectHome;
  sessions: { id: string; title: string; updatedAt: string }[];
  stamp: unknown;
  active: boolean;
  onAction: (action: OverviewAction) => void;
}) {
  const [filter, setFilter] = useState<JournalFilter>("all");
  const [query, setQuery] = useState("");
  const history = useCommits(workspaceId, root, active, stamp);
  const { map } = useProjectMap({ workspaceId, root, enabled: active, stamp });
  const input: JournalInput = useMemo(
    () => ({
      commits: history.commits,
      executions: data.executions,
      notes: data.notes,
      versions: data.papers.flatMap((item) =>
        !item.paper.archived && item.revision
          ? [
              {
                title: item.paper.title,
                capturedAt: item.revision.capturedAt,
                revisionId: item.revision.id,
              },
            ]
          : [],
      ),
      edits: data.changes.map((change) => ({
        id: change.id,
        capturedAt: change.body.capturedAt,
        state: change.body.state,
        instruction: change.body.instruction,
      })),
      sessions,
    }),
    [history.commits, data, sessions],
  );
  const entries = useMemo(() => journalEntries(input), [input]);
  const now = Date.now();
  const days = journalDays(entries, filter, query, now);
  const [noteDay, setNoteDay] = useState<JournalDay | null>(null);
  // A note covers the whole day, whatever the filter shows.
  const wholeDay = (key: string) =>
    journalDays(entries, "all", "", now).find((day) => day.key === key) ?? null;
  const decisions = journalDecisions(data.notes);
  const open = journalOpen(data.notes, map);
  return (
    <div className="journal">
      <div className="journal-tools">
        <SegmentedControl
          label="Show in the journal"
          value={filter}
          onChange={setFilter}
          options={JOURNAL_FILTERS.map((item) => ({
            value: item.id,
            label: item.label,
          }))}
        />
        <label className="journal-search">
          <Icon name="search" />
          <span className="sr-only">Search the journal</span>
          <input
            type="search"
            className="ui-input"
            placeholder="Search the journal"
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
        </label>
      </div>
      <div className="journal-columns">
        <div className="journal-days">
          {history.repository === false && filter !== "decisions" && (
            <p className="project-page-hint">
              This folder is not a Git repository, so the journal lists only
              Pipeline’s own records: runs, versions, edits and decisions.
            </p>
          )}
          {history.error && (
            <Notice
              tone="error"
              title="Couldn't read the project history."
              action={
                <Button size="sm" onClick={() => history.retry()}>
                  Retry
                </Button>
              }
            >
              {history.error}
            </Notice>
          )}
          {history.loading && !days.length && (
            <Skeleton label="Loading the journal…" lines={4} />
          )}
          {days.map((day) => (
            <section key={day.key} aria-label={day.label}>
              <div className="journal-day-heading">
                <h2 className="journal-day">{day.label}</h2>
                <button
                  type="button"
                  className="project-home-link"
                  onClick={() => setNoteDay(wholeDay(day.key))}
                >
                  Write a session note…
                </button>
              </div>
              <ul className="journal-entries">
                {day.entries.map((entry) => (
                  <li
                    key={entry.id}
                    data-attention={entry.attention || undefined}
                  >
                    <time
                      dateTime={new Date(entry.at).toISOString()}
                      className="journal-time"
                    >
                      {new Date(entry.at).toLocaleTimeString(undefined, {
                        hour: "numeric",
                        minute: "2-digit",
                      })}
                    </time>
                    <Icon
                      name={KIND_ICON[entry.kind]}
                      className="journal-kind"
                    />
                    <div className="journal-body">
                      <p>
                        <strong>{entry.who}</strong> {entry.title}
                      </p>
                      {entry.detail && (
                        <p className="journal-detail">{entry.detail}</p>
                      )}
                    </div>
                    {entry.action && (
                      <button
                        type="button"
                        className="project-home-link"
                        onClick={() => onAction(entry.action!)}
                      >
                        {entry.action.label}
                      </button>
                    )}
                  </li>
                ))}
              </ul>
            </section>
          ))}
          {!days.length &&
            !history.loading &&
            (query || filter !== "all" ? (
              <EmptyState
                title="No matches."
                action={
                  <Button
                    onClick={() => {
                      setQuery("");
                      setFilter("all");
                    }}
                  >
                    Clear filters
                  </Button>
                }
              />
            ) : (
              <EmptyState
                title="No activity yet."
                description="Runs, versions, edits and decisions appear here as you work."
              />
            ))}
          {history.more && (
            <Button disabled={history.loading} onClick={history.older}>
              {history.loading ? "Reading…" : "Show older commits"}
            </Button>
          )}
        </div>
        <aside className="journal-aside">
          <section aria-label="Decisions">
            <h2>Decisions</h2>
            {decisions.length ? (
              <ul className="journal-notes">
                {decisions.map((decision) => (
                  <li
                    key={decision.id}
                    data-retired={decision.retired || undefined}
                  >
                    <button
                      type="button"
                      onClick={() =>
                        onAction({
                          kind: "notes",
                          label: "Open note",
                          noteId: decision.id,
                        })
                      }
                    >
                      {decision.retired ? (
                        <s>{decision.body}</s>
                      ) : (
                        decision.body
                      )}
                      {decision.retired && (
                        <span className="sr-only"> (retired)</span>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="journal-detail">
                Decisions you keep in a conversation or in Notes appear here.
              </p>
            )}
          </section>
          <section aria-label="Left open">
            <h2>Left open</h2>
            {open.length ? (
              <ul className="journal-notes">
                {open.slice(0, 12).map((item) => (
                  <li key={item.id}>
                    <button
                      type="button"
                      onClick={() =>
                        onAction(
                          item.location
                            ? {
                                kind: "file",
                                label: "Open",
                                location: item.location,
                              }
                            : {
                                kind: "notes",
                                label: "Open note",
                                noteId: item.noteId,
                              },
                        )
                      }
                    >
                      {item.text}
                      {item.location && (
                        <span className="journal-detail map-mono">
                          {" "}
                          {item.location.path}:{item.location.line}
                        </span>
                      )}
                    </button>
                  </li>
                ))}
              </ul>
            ) : (
              <p className="journal-detail">
                Open questions, next steps and notes left in the text appear
                here.
              </p>
            )}
          </section>
        </aside>
      </div>
      <SessionNoteDialog
        workspaceId={workspaceId}
        day={noteDay}
        onClose={() => setNoteDay(null)}
      />
    </div>
  );
}
