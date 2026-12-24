/** Deadlines: the researcher's own dates (grants, submissions, referee
 * reports, teaching) beside action-item due dates and paper revision dates,
 * nearest first. Own dates stay on this computer in the local plan; the
 * other two are read from their owners. A date stays listed for two weeks
 * after it passes. */
import { useState } from "react";
import Button from "../../ui/Button";
import Select from "../../ui/Select";
import { Icon } from "../../ui/icons";
import { actions, useRows } from "./data";
import {
  deadlineKinds,
  taskKey,
  type Deadline,
  type DeadlineKind,
  type Planning,
} from "./plan";
import { Action, List, project, Row, type Props } from "./Rows";
import { limitOf } from "./layout";
import { countdown, dayLabel, dayOf, daysUntil, ymd } from "./days";

type Entry = {
  id: string;
  title: string;
  at: number;
  kind: string;
  projectId: string;
  own?: Deadline;
};
const KEEP_DAYS = 14;

export default function Deadlines({
  tile,
  ids,
  projects,
  revision,
  planning,
}: Props & { planning: Planning }) {
  const { plan, update } = planning;
  const [editing, edit] = useState<Deadline | "new" | null>(null);
  const due = useRows(
    "actions",
    Object.keys(plan.due).length
      ? projects.filter((p) => p.nextTask !== null).map((p) => p.id)
      : [],
    revision,
    actions,
  );
  const inScope = (id: string) => ids.includes("all") || ids.includes(id);
  const entries: Entry[] = (plan.deadlines ?? [])
    .filter((d) => inScope(d.projectId))
    .map((d) => ({ ...d, kind: deadlineKinds[d.kind], own: d }));
  for (const [p, r] of due.rows)
    for (const t of r.data?.records ?? []) {
      const at = plan.due[taskKey(p, t.id)];
      if (at)
        entries.push({
          id: "due" + t.id,
          title: t.body.objective,
          at,
          kind: "Action item",
          projectId: p,
        });
    }
  for (const p of projects) {
    const at = p.submission?.dueOn ? dayOf(p.submission.dueOn) : null;
    if (at)
      entries.push({
        id: "revision" + p.id,
        title: "Revision for " + (p.submission?.journal || p.name),
        at,
        kind: "Revision",
        projectId: p.id,
      });
  }
  const now = Date.now();
  const shown = entries
    .filter((e) => daysUntil(e.at, now) >= -KEEP_DAYS)
    .sort((a, b) => a.at - b.at);
  const name = (id: string) => projects.find((p) => p.id === id)?.name;
  function save(form: HTMLFormElement) {
    const data = new FormData(form);
    const title = String(data.get("title")).trim();
    const at = dayOf(String(data.get("day")));
    if (!title || !at) return;
    const next: Deadline = {
      id: editing && editing !== "new" ? editing.id : crypto.randomUUID(),
      title,
      at,
      kind: String(data.get("kind")) as DeadlineKind,
      projectId: String(data.get("project") ?? projects[0].id),
    };
    const rest = (plan.deadlines ?? []).filter((d) => d.id !== next.id);
    if (update({ ...plan, deadlines: [...rest, next] })) edit(null);
  }
  return (
    <>
      {editing && (
        <DeadlineForm
          key={editing === "new" ? "new" : editing.id}
          value={editing === "new" ? undefined : editing}
          projects={projects}
          limited={!ids.includes("all") && projects.length === 1}
          save={save}
          cancel={() => edit(null)}
        />
      )}
      <List
        {...due}
        projects={projects}
        limit={limitOf(tile)}
        empty="No upcoming deadlines."
        rows={shown.map((e) => {
          const days = daysUntil(e.at, now);
          return (
            <Row
              key={e.id}
              title={e.title}
              meta={[e.kind, name(e.projectId), dayLabel(e.at)]
                .filter(Boolean)
                .join(" · ")}
              status={
                <span className={days < 0 ? "dash-overdue" : "dash-meta"}>
                  {countdown(e.at, now)}
                </span>
              }
              onClick={() =>
                e.own
                  ? edit(e.own)
                  : project(
                      e.projectId,
                      e.kind === "Revision" ? "overview" : "tasks",
                    )
              }
              extra={
                e.own && (
                  <Action
                    label={"Remove " + e.title}
                    icon="close"
                    onClick={() =>
                      update({
                        ...plan,
                        deadlines: (plan.deadlines ?? []).filter(
                          (d) => d.id !== e.id,
                        ),
                      })
                    }
                  />
                )
              }
            />
          );
        })}
        more={
          !editing && (
            <Button size="sm" variant="quiet" onClick={() => edit("new")}>
              <Icon name="plus" size="md" />
              Add deadline
            </Button>
          )
        }
      />
    </>
  );
}

function DeadlineForm({
  value,
  projects,
  limited,
  save,
  cancel,
}: {
  value?: Deadline;
  projects: Props["projects"];
  /** The section shows one project, so there is nothing to choose. */
  limited: boolean;
  save: (form: HTMLFormElement) => void;
  cancel: () => void;
}) {
  const [kind, setKind] = useState<DeadlineKind>(value?.kind ?? "other");
  const [projectId, setProject] = useState(value?.projectId ?? "all");
  return (
    <form
      className="dash-detail"
      onSubmit={(e) => {
        e.preventDefault();
        save(e.currentTarget);
      }}
    >
      <input
        className="ui-input"
        name="title"
        aria-label="Deadline"
        placeholder="Deadline"
        defaultValue={value?.title}
        required
        maxLength={240}
      />
      <input
        className="ui-input"
        type="date"
        name="day"
        aria-label="Date"
        defaultValue={value ? ymd(value.at) : ""}
        required
      />
      <input type="hidden" name="kind" value={kind} />
      <Select
        label="Kind of deadline"
        value={kind}
        options={Object.entries(deadlineKinds).map(([v, label]) => ({
          value: v as DeadlineKind,
          label,
        }))}
        onChange={setKind}
      />
      {!limited && (
        <>
          <input type="hidden" name="project" value={projectId} />
          <Select
            label="Deadline project"
            value={projectId}
            options={[
              { value: "all", label: "No project" },
              ...projects.map((p) => ({ value: p.id, label: p.name })),
            ]}
            onChange={setProject}
          />
        </>
      )}
      <div className="dash-tools">
        <Button size="sm" variant="primary" type="submit">
          Save
        </Button>
        <Button size="sm" variant="quiet" onClick={cancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
