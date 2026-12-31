/** Upcoming occurrences and user-planned time. A brief is read only on
 * demand and uses an explicit cutoff independent of last project visits.
 * Background updates refresh an open brief's data in place; they never
 * remount it, so the project chosen for meeting prep stays chosen. */
import { useState } from "react";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import { taskClient } from "../../lib/taskClient";
import { router } from "../../lib/router";
import { projectMapClient } from "../../lib/project-map/client";
import { actions, useSource, type Project } from "./data";
import { useActionItems } from "./useActionItems";
import {
  AddButton,
  date,
  List,
  Minutes,
  project,
  Row,
  type Props,
} from "./Rows";
import { deadlineKinds, type Planning, taskKey } from "./plan";
import { dayOf, daysUntil } from "./days";
import type { Connections } from "./feeds";
import { Commit } from "./commit";
import { limitOf } from "./layout";
import { conversationClient } from "../../lib/workbench/conversationClient";

type Slot = {
  id: string;
  title: string;
  start: number;
  end?: number;
  projectId?: string;
  previous?: number;
  source: string;
  allDay?: boolean;
  block?: boolean;
  scheduled?: boolean;
  deadline?: boolean;
  link?: (id: string) => void;
  seriesLinked?: boolean;
};
function Brief({
  slot,
  projects,
  revision,
  onConversation,
}: {
  slot: Slot;
  projects: Project[];
  revision: number;
  onConversation: (id: string) => void;
}) {
  const [id, setId] = useState(
    slot.projectId === "all" ? "" : (slot.projectId ?? ""),
  );
  const p = projects.find((p) => p.id === id);
  const [since] = useState(() =>
    slot.previous && slot.previous < Date.now()
      ? slot.previous
      : Date.now() - 7 * 86400000,
  );
  return (
    <div className="dash-detail">
      <span>
        {slot.title} · {date(slot.start)}
        {slot.end && slot.end > slot.start && !slot.allDay
          ? " – " + date(slot.end)
          : ""}
      </span>
      <Select
        label="Prepare for meeting"
        placeholder="Choose a project for meeting prep"
        value={id}
        options={projects.map((p) => ({ label: p.name, value: p.id }))}
        onChange={setId}
      />
      {slot.link && p && id !== slot.projectId && (
        <Button size="sm" variant="quiet" onClick={() => slot.link?.(id)}>
          Link this series to {p.name}
        </Button>
      )}
      {slot.seriesLinked && slot.link && (
        <Button size="sm" variant="quiet" onClick={() => slot.link?.("")}>
          Remove series link
        </Button>
      )}
      {p && (
        <Context
          key={p.id}
          p={p}
          since={since}
          revision={revision}
          onConversation={onConversation}
        />
      )}
    </div>
  );
}
const Problem = ({ children }: { children: string }) => (
  <Notice tone="error" variant="inline">
    {children}
  </Notice>
);
function Context({
  p,
  since,
  revision,
  onConversation,
}: {
  p: Project;
  since: number;
  revision: number;
  onConversation: (id: string) => void;
}) {
  const changes = useSource(
    "brief-history:" + p.id + ":" + since,
    revision,
    async () => {
      if (!p.root) return { commits: [], more: false };
      const result = await projectMapClient.since(
        p.id,
        new Date(since).toISOString(),
      );
      return { commits: result.commits, more: result.truncated };
    },
  );
  const tasks = useSource("brief-actions:" + p.id, revision, () =>
    actions(p.id),
  );
  const chat = useSource("brief-chat:" + p.id, revision, () =>
    conversationClient.index(false, false, "", false, null, p.id, 1),
  );
  const entries = changes.data?.commits;
  const last = chat.data?.items[0]?.session;
  return (
    <>
      <strong>Changes since {date(since)}</strong>
      {changes.pending && !changes.data ? (
        <Spinner inline label="Loading commits…" />
      ) : changes.error ? (
        <Problem>{changes.error}</Problem>
      ) : entries?.length ? (
        entries
          .slice(0, 5)
          .map((commit) => (
            <Commit key={commit.sha} commit={commit} projects={[p]} />
          ))
      ) : (
        <EmptyState compact title="No recent commits." />
      )}
      {(changes.data?.more || (entries?.length ?? 0) > 5) && (
        <Button
          size="sm"
          variant="quiet"
          onClick={() => project(p.id, "journal")}
        >
          Open full journal
        </Button>
      )}
      <strong>Open action items</strong>
      {tasks.pending && !tasks.data ? (
        <Spinner inline label="Loading action items…" />
      ) : tasks.error ? (
        <Problem>{tasks.error}</Problem>
      ) : tasks.data?.records.length ? (
        tasks.data.records.slice(0, 3).map((t) => (
          <button
            type="button"
            className="dash-path"
            key={t.id}
            onClick={() => project(p.id, "tasks")}
          >
            {t.body.objective}
          </button>
        ))
      ) : (
        <EmptyState compact title="No open items." />
      )}
      {last && (
        <Row
          title={last.title}
          meta="Last conversation"
          onClick={() => onConversation(last.id)}
        />
      )}
      {chat.error && <Problem>{chat.error}</Problem>}
    </>
  );
}
export default function Schedule({
  planning,
  projects,
  ids,
  tile,
  revision,
  autoRevision,
  connections,
  onConversation,
}: Props & {
  planning: Planning;
  connections: Connections;
  onConversation: (id: string) => void;
}) {
  const { plan, update } = planning;
  const [adding, setAdding] = useState(false);
  const [open, setOpen] = useState("");
  const [id, select] = useState("");
  const now = Date.now();
  const schedules = useSource("schedules", autoRevision, () =>
    taskClient.schedules(),
  );
  const due = useActionItems(projects, plan.due, revision, { onlyDue: true });
  function inScope(p?: string | null) {
    return ids.includes("all") || (!!p && ids.includes(p));
  }
  const slots: Slot[] = plan.blocks
    .filter((b) => inScope(b.projectId) && b.end >= now)
    .map((b) => ({
      ...b,
      source: b.taskId ? "Work block" : "Meeting",
      block: true,
    }));
  for (const s of schedules.data ?? [])
    if (
      s.enabled &&
      s.nextDueAt != null &&
      s.trigger.kind !== "event" &&
      inScope(s.scope.workspaceId)
    ) {
      slots.push({
        id: "run" + s.id,
        source: s.blockingRun ? "Waiting for previous run" : "Automation",
        title: s.name,
        start: s.nextDueAt * 1000,
        projectId: s.scope.workspaceId ?? undefined,
        scheduled: true,
      });
    }
  for (const feed of connections.feeds)
    for (const event of feed.events) {
      const seriesLinked = Object.prototype.hasOwnProperty.call(
        feed.projects,
        event.series,
      );
      const projectId = seriesLinked
        ? feed.projects[event.series]
        : feed.projectId;
      if (inScope(projectId) && Math.max(event.start, event.end) >= now)
        slots.push({
          ...event,
          id: feed.id + event.id,
          projectId,
          seriesLinked,
          link: connections.saving
            ? undefined
            : (id) => connections.assign(feed.id, event.series, id),
          source: feed.label,
        });
    }
  for (const [p, r] of due.rows)
    for (const t of r.data?.records ?? []) {
      const start = plan.due[taskKey(p, t.id)];
      if (start)
        slots.push({
          id: "due" + t.id,
          title: t.body.objective,
          projectId: p,
          start,
          source: start < now ? "Overdue" : "Due",
          deadline: true,
        });
    }
  // The researcher's own deadlines and paper revision dates, until the day.
  for (const d of plan.deadlines ?? [])
    if (inScope(d.projectId) && daysUntil(d.at, now) >= 0)
      slots.push({
        id: "deadline" + d.id,
        title: d.title,
        projectId: d.projectId,
        start: d.at,
        source: deadlineKinds[d.kind],
        deadline: true,
        allDay: true,
      });
  for (const p of projects) {
    const at = p.submission?.dueOn ? dayOf(p.submission.dueOn) : null;
    if (at && daysUntil(at, now) >= 0)
      slots.push({
        id: "revision" + p.id,
        title: "Revision for " + (p.submission?.journal || p.name),
        projectId: p.id,
        start: at,
        source: "Revision",
        deadline: true,
        allDay: true,
      });
  }
  const target =
    projects.length === 1
      ? projects[0].id
      : id === "all" || projects.some((p) => p.id === id)
        ? id
        : "";
  const local = new Date(now).toDateString();
  return (
    <>
      {adding && (
        <form
          className="dash-detail"
          onSubmit={(e) => {
            e.preventDefault();
            const data = new FormData(e.currentTarget),
              start = Date.parse(String(data.get("start"))),
              title = String(data.get("title")).trim();
            if (
              title &&
              Number.isFinite(start) &&
              update({
                ...plan,
                blocks: [
                  ...plan.blocks,
                  {
                    id: crypto.randomUUID(),
                    title,
                    start,
                    end: start + Number(data.get("duration")) * 60000,
                    projectId: target || "all",
                  },
                ],
              })
            )
              setAdding(false);
          }}
        >
          <TextField
            label="Meeting title"
            hideLabel
            name="title"
            placeholder="Meeting title"
            required
            maxLength={240}
          />
          {projects.length !== 1 && (
            <Select
              label="Meeting project"
              placeholder="Choose a project"
              value={id}
              options={[
                ...(ids.includes("all")
                  ? [{ label: "No project", value: "all" }]
                  : []),
                ...projects.map((p) => ({ label: p.name, value: p.id })),
              ]}
              onChange={select}
            />
          )}
          <TextField
            label="Starts"
            name="start"
            type="datetime-local"
            required
          />
          <Minutes name="duration" initial={30} min={1} />
          <div className="dash-tools">
            <Button
              size="sm"
              variant="primary"
              type="submit"
              disabled={!target && !ids.includes("all")}
            >
              Add meeting
            </Button>
            <Button size="sm" variant="quiet" onClick={() => setAdding(false)}>
              Cancel
            </Button>
          </div>
        </form>
      )}
      <List
        limit={limitOf(tile)}
        pending={schedules.pending || due.pending}
        projects={projects}
        errors={[
          ...due.errors,
          ...(schedules.error
            ? [{ id: "schedule", message: schedules.error }]
            : []),
        ]}
        empty="No upcoming meetings or work."
        rows={slots
          .sort((a, b) => a.start - b.start)
          .map((slot) => {
            const d = new Date(slot.start);
            const today = d.toDateString() === local;
            const day = d.toLocaleDateString(undefined, {
              month: "short",
              day: "numeric",
            });
            const time = slot.allDay
              ? "All day"
              : d.toLocaleTimeString(undefined, {
                  hour: "numeric",
                  minute: "2-digit",
                });
            const p = projects.find((p) => p.id === slot.projectId);
            return (
              <div key={slot.id} className="dash-slot">
                <Row
                  title={slot.title}
                  lead={
                    <time dateTime={d.toISOString()}>
                      {!today && <span>{day}</span>}
                      {time}
                    </time>
                  }
                  meta={[p?.name, slot.source].filter(Boolean).join(" · ")}
                  expanded={
                    slot.scheduled || slot.deadline
                      ? undefined
                      : open === slot.id
                  }
                  onClick={() => {
                    if (slot.scheduled)
                      void router.navigate({
                        page: "tasks",
                        view: "scheduled",
                      });
                    else if (slot.deadline) {
                      if (p)
                        project(
                          p.id,
                          slot.source === "Revision" ? "overview" : "tasks",
                        );
                    } else setOpen(open === slot.id ? "" : slot.id);
                  }}
                />
                {open === slot.id && (
                  <>
                    {/* A new series link resets the choice; refreshes do not. */}
                    <Brief
                      key={slot.projectId ?? ""}
                      slot={slot}
                      projects={projects}
                      revision={revision}
                      onConversation={onConversation}
                    />
                    {slot.block && (
                      <Button
                        size="sm"
                        variant="quiet"
                        onClick={() => {
                          if (
                            update({
                              ...plan,
                              blocks: plan.blocks.filter(
                                (b) => b.id !== slot.id,
                              ),
                            })
                          )
                            setOpen("");
                        }}
                      >
                        Remove from schedule
                      </Button>
                    )}
                  </>
                )}
              </div>
            );
          })}
      />
      {!adding && (
        <AddButton label="Add meeting" onClick={() => setAdding(true)} />
      )}
    </>
  );
}
