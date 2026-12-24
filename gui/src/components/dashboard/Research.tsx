/** Live project, conversation, discovery, and commit lists. Opening Dashboard
 * never advances a project's last-visit date or fetches from a remote. */
import { useState } from "react";
import { appEvents } from "../../lib/appEvents";
import { router } from "../../lib/router";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { workStatus } from "../../lib/workStatus";
import { relativeTime } from "../../lib/time";
import WorkStatus from "../../ui/WorkStatus";
import {
  automationFilterLabels,
  automationTypeLabel,
} from "../../lib/automationClient";
import { newOperation } from "../../lib/workspaceSessionState";
import {
  conversationClient,
  type ConversationIndexRow,
} from "../../lib/workbench/conversationClient";
import { MoveConversationDialog } from "../WorkspaceConversationActions";
import {
  actions,
  chats,
  commits,
  runRoute,
  runs,
  useRows,
  type FolderCommit,
} from "./data";
import { Action, List, project, quiet, Row, type Props } from "./Rows";
import { loadAttentionPreferences } from "../../lib/project-overview/attention";
import { Commit } from "./commit";
import { limitOf } from "./layout";

export function Projects({ projects, tile }: Props) {
  return (
    <List
      rows={projects.map((p) => (
        <Row
          key={p.id}
          title={p.name}
          meta={
            p.nextTask?.title ?? p.activity?.title ?? relativeTime(p.updatedAt)
          }
          onClick={() => project(p.id, "overview")}
        />
      ))}
      limit={limitOf(tile)}
      pending={false}
      empty="No projects in this view."
    />
  );
}
export function Conversations({
  tile,
  ids,
  projects,
  revision,
  onConversation,
  all,
}: { onConversation: (id: string) => void; all: Props["projects"] } & Props) {
  const data = useRows(
    "chat:" + JSON.stringify([tile.query, tile.archived]),
    ids,
    revision,
    (id) => chats(id, tile),
  );
  const [moving, setMoving] = useState<ConversationIndexRow["session"] | null>(
    null,
  );
  const [busy, setBusy] = useState(false),
    [error, setError] = useState<string | null>(null);
  async function move(workspaceId: string | null) {
    if (!moving || busy) return;
    setBusy(true);
    setError(null);
    try {
      const latest = await conversationClient.sessionSnapshot(moving.id);
      if (latest.session.workspaceId !== moving.workspaceId)
        throw Error(
          "This conversation has moved. Refresh to see its current project.",
        );
      await conversationClient.moveSession({
        sessionId: moving.id,
        workspaceId,
        expectedRevision: latest.session.revision,
        operationId: newOperation("move-session"),
      });
      appEvents.emit("conversations-changed", {});
      setMoving(null);
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  const entries = [...data.rows.values()]
    .flatMap((r) => r.data?.items ?? [])
    .sort(
      (a, b) =>
        Date.parse(b.session.updatedAt) - Date.parse(a.session.updatedAt),
    );
  return (
    <>
      {(tile.query || tile.archived) && (
        <p className="dash-meta">
          {[tile.archived ? "Archived" : null, tile.query]
            .filter(Boolean)
            .join(" · ")}
        </p>
      )}
      <List
        {...data}
        projects={projects}
        rows={entries.map(({ session, projectName }) => (
          <Row
            key={session.id}
            title={session.title}
            meta={
              (projectName || "No project") +
              " · " +
              relativeTime(session.updatedAt)
            }
            onClick={() => onConversation(session.id)}
            extra={
              all.length > 0 && (
                <Action
                  label={
                    (session.workspaceId
                      ? "Change project for "
                      : "Move to project · ") + session.title
                  }
                  icon="folder-open"
                  onClick={() => {
                    setMoving(session);
                    setError(null);
                  }}
                />
              )
            }
          />
        ))}
        limit={limitOf(tile)}
        empty={
          tile.scope === "unfiled"
            ? "No unfiled conversations."
            : "No conversations in this view."
        }
      />
      {moving && (
        <MoveConversationDialog
          session={moving}
          workspaces={all.map((p) => ({ ...p, archivedAt: null }))}
          busy={busy}
          error={error}
          onMove={(id) => void move(id)}
          onClose={() => setMoving(null)}
        />
      )}
    </>
  );
}
export function Commits({ tile, projects, revision }: Props) {
  const data = useRows(
    "history",
    projects.map((p) => p.id),
    revision,
    commits,
  );
  const merged = new Map<
    string,
    { commit: FolderCommit; projects: Props["projects"] }
  >();
  for (const p of projects)
    for (const commit of data.rows.get(p.id)?.data?.commits ?? []) {
      const row = merged.get(commit.sha);
      if (row) row.projects.push(p);
      else merged.set(commit.sha, { commit, projects: [p] });
    }
  const rows = [...merged.values()].sort(
    (a, b) => Date.parse(b.commit.date) - Date.parse(a.commit.date),
  );
  return (
    <List
      {...data}
      projects={projects}
      limit={limitOf(tile)}
      empty="No local commits in available project folders."
      errors={[
        ...data.errors,
        ...projects.flatMap((p) =>
          (data.rows.get(p.id)?.data?.problems ?? []).map((message) => ({
            id: p.id,
            message,
          })),
        ),
        ...projects
          .filter((p) => p.missingRootAt)
          .map((p) => ({ id: p.id, message: "Project folder unavailable." })),
      ]}
      rows={rows.map((r) => (
        <Commit key={r.commit.sha} {...r} />
      ))}
    />
  );
}

export function Automations({
  tile,
  ids,
  projects,
  autoRevision,
  revision,
}: Props) {
  const kind =
    tile.kind === "discovery"
      ? "discovery"
      : tile.kind === "attention"
        ? "attention"
        : "runs";
  const attention = kind === "attention";
  const filter = tile.runFilter;
  const key = kind + JSON.stringify(filter);
  const active = useRows(
    "active:" + key,
    filter?.view === "history" ? [] : ids,
    autoRevision,
    (id) => runs(id, kind, false, filter),
  );
  const history = useRows(
    "history:" + key,
    attention || filter?.view === "active" ? [] : ids,
    autoRevision,
    (id) => runs(id, kind, true, filter),
  );
  const pinned = useRows(
    "actions",
    attention
      ? projects
          .filter(
            (p) =>
              p.nextTask &&
              Object.keys(loadAttentionPreferences(p.id)).some((k) =>
                k.startsWith("task-"),
              ),
          )
          .map((p) => p.id)
      : [],
    revision,
    actions,
  );
  const recovery = attention
    ? projects
        .filter((p) => p.interruptedEdits)
        .map((p) => (
          <Row
            key={p.id}
            title="Recover interrupted edits"
            meta={p.name}
            status={<WorkStatus state="attention" />}
            onClick={() => project(p.id, "edits", p.interruptedFolder)}
          />
        ))
    : [];
  const summaries = [active, history].flatMap((page, i) =>
    [...page.rows.values()]
      .flatMap((r) => r.data ?? [])
      .sort((a, b) => b.updatedAt - a.updatedAt)
      .map((r) => {
        const state = workStatus(r.state, r.kind);
        const name =
          projects.find((p) => p.id === r.workspaceId)?.name ?? r.projectName;
        const choose =
          r.kind === "discovery" && r.state === "awaitingSelection";
        return (
          <Row
            key={r.kind + r.id}
            title={choose ? "Choose projects to develop" : r.name}
            meta={[
              name,
              automationTypeLabel(r),
              choose ? r.name : state.detail,
              r.shortlistCount ? r.shortlistCount + " shortlisted" : null,
            ]
              .filter(Boolean)
              .join(" · ")}
            status={<WorkStatus state={r.state} />}
            time={relativeTime(r.updatedAt * 1000)}
            onClick={() => void router.navigate(runRoute(r, i === 1))}
          />
        );
      }),
  );
  const notes = attention
    ? projects.flatMap((p) => {
        const prefs = loadAttentionPreferences(p.id);
        const items = (pinned.rows.get(p.id)?.data?.records ?? [])
          .filter((t) => {
            const pref = prefs["task-" + t.id];
            return (
              pref?.pinned &&
              pref.version === String(t.revision) &&
              (pref.pinnedUntil ?? Infinity) > Date.now() &&
              (pref.laterUntil ?? 0) <= Date.now() &&
              t.body.status !== "deferred"
            );
          })
          .map((t) => (
            <Row
              key={t.id}
              title={t.body.objective}
              meta={p.name + " · Pinned for today"}
              onClick={() => project(p.id, "tasks")}
            />
          ));
        if (p.proposedNotes)
          items.push(
            <Row
              key={"note" + p.id}
              title={
                p.proposedNotes === 1
                  ? "Review a suggested note"
                  : "Review suggested notes (" + p.proposedNotes + ")"
              }
              meta={p.name}
              onClick={() => project(p.id, "memory")}
            />,
          );
        return items;
      })
    : [];
  return (
    <>
      {filter && (
        <p className="dash-meta">
          {[
            filter.view === "active" ? "Active" : "History",
            automationFilterLabels(filter.view, filter).type,
            automationFilterLabels(filter.view, filter).status,
            filter.project,
            filter.query,
          ]
            .filter(Boolean)
            .join(" · ")}
        </p>
      )}
      <List
        pending={active.pending || history.pending || pinned.pending}
        errors={[...active.errors, ...history.errors, ...pinned.errors]}
        projects={projects}
        limit={limitOf(tile)}
        rows={[...recovery, ...summaries, ...notes]}
        empty={
          attention
            ? "Nothing needs you right now."
            : kind === "discovery"
              ? "No discoveries yet."
              : "No automations yet."
        }
        more={
          !attention && (
            <button
              className={quiet}
              onClick={() =>
                void router.navigate({
                  page: "tasks",
                  create: !summaries.length,
                })
              }
            >
              {summaries.length ? "All automations" : "New automation"}
            </button>
          )
        }
      />
    </>
  );
}
