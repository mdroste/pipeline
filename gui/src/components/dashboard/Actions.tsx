/** Mutations use the same operations and optimistic revisions as Notes.
 * Due dates and work blocks are separate local planning choices. */
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Notice from "../../ui/Notice";
import TextField from "../../ui/TextField";
import { useState } from "react";
import {
  projectClient,
  type ProjectRecord,
  type ResearchTask,
} from "../../lib/projectClient";
import { appEvents } from "../../lib/appEvents";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Select from "../../ui/Select";
import { useActionItems } from "./useActionItems";
import {
  date,
  Action,
  AddButton,
  List,
  Minutes,
  project,
  Row,
  type Props,
} from "./Rows";
import { type Planning, taskKey, localTime } from "./plan";
import { limitOf } from "./layout";

type Task = ProjectRecord<ResearchTask>;
export default function Actions({
  projects,
  tile,
  revision,
  refresh,
  planning,
}: { planning: Planning } & Props) {
  const { plan, update } = planning;
  const [creating, setCreating] = useState(false);
  const [editing, setEditing] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [objective, setObjective] = useState(""),
    [selected, select] = useState("");
  const target =
    projects.length === 1
      ? projects[0].id
      : projects.find((p) => p.id === selected)?.id;
  const data = useActionItems(projects, plan.due, revision, {
    query: tile.query,
  });
  const items = projects
    .flatMap((p) =>
      (data.rows.get(p.id)?.data?.records ?? []).map((t) => ({
        p,
        t,
        due: plan.due[taskKey(p.id, t.id)],
      })),
    )
    .sort(
      (a, b) =>
        (a.due ?? Infinity) - (b.due ?? Infinity) ||
        Date.parse(b.t.updatedAt) - Date.parse(a.t.updatedAt),
    );
  async function mutate(task?: Task) {
    if (busy || (!task && (!target || !objective.trim()))) return;
    setBusy(true);
    setError("");
    try {
      if (task)
        await projectClient.mutate(task.workspaceId, {
          action: "updateTask",
          taskId: task.id,
          expectedRevision: task.revision,
          status: "completed",
        });
      else
        await projectClient.mutate(target!, {
          action: "createTask",
          objective: objective.trim(),
          anchorId: null,
          expectedOutputs: [],
          expectedChecks: [],
        });
      if (!task) {
        setCreating(false);
        setObjective("");
      }
      appEvents.emit("projects-changed", {});
      refresh();
    } catch (e) {
      setError(workbenchErrorMessage(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <>
      {tile.query && <p className="dash-meta">{tile.query}</p>}
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
      {creating && (
        <form
          className="dash-detail"
          onSubmit={(e) => {
            e.preventDefault();
            void mutate();
          }}
        >
          {projects.length !== 1 && (
            <Select
              label="Project for action item"
              placeholder="Choose a project"
              options={projects.map((p) => ({ label: p.name, value: p.id }))}
              value={target ?? ""}
              onChange={select}
            />
          )}
          <TextField
            label="Action item"
            hideLabel
            required
            placeholder="What needs doing?"
            maxLength={2000}
            value={objective}
            onChange={(e) => setObjective(e.target.value)}
          />
          <div className="dash-tools">
            <Button
              size="sm"
              variant="primary"
              type="submit"
              disabled={busy || !objective.trim() || !target}
            >
              Add action item
            </Button>
            <Button
              size="sm"
              variant="quiet"
              disabled={busy}
              onClick={() => setCreating(false)}
            >
              Cancel
            </Button>
          </div>
        </form>
      )}
      <List
        {...data}
        projects={projects}
        limit={limitOf(tile)}
        empty={
          projects.length
            ? "No open action items."
            : "Open a project to add an action item."
        }
        rows={items.map(({ p, t, due }) => {
          const key = taskKey(p.id, t.id);
          return (
            <div className="dash-task" key={key}>
              <Row
                title={t.body.objective}
                meta={[
                  p.name,
                  t.body.status === "investigating"
                    ? "In progress"
                    : t.body.status === "deferred"
                      ? "Later"
                      : null,
                  due
                    ? (due < Date.now() ? "Overdue · " : "Due ") + date(due)
                    : null,
                ]
                  .filter(Boolean)
                  .join(" · ")}
                onClick={() => project(p.id, "tasks")}
                lead={
                  <Checkbox
                    hideLabel
                    checked={false}
                    label={"Complete " + t.body.objective}
                    disabled={busy || data.rows.get(p.id)?.pending}
                    onChange={() => void mutate(t)}
                  />
                }
                extra={
                  <Action
                    label={"Plan " + t.body.objective}
                    icon="clock"
                    onClick={() => setEditing(editing === key ? "" : key)}
                  />
                }
              />
              {editing === key && (
                <form
                  className="dash-detail"
                  onSubmit={(e) => {
                    e.preventDefault();
                    const form = new FormData(e.currentTarget);
                    const start = Date.parse(String(form.get("start")));
                    const deadline = Date.parse(String(form.get("deadline")));
                    const next = { ...plan.due };
                    if (Number.isFinite(deadline)) next[key] = deadline;
                    else delete next[key];
                    const blocks = Number.isFinite(start)
                      ? [
                          ...plan.blocks,
                          {
                            id: crypto.randomUUID(),
                            title: t.body.objective,
                            start,
                            end: start + 60000 * Number(form.get("minutes")),
                            taskId: t.id,
                            projectId: p.id,
                          },
                        ]
                      : plan.blocks;
                    if (update({ ...plan, due: next, blocks })) setEditing("");
                  }}
                >
                  <TextField
                    label="Due"
                    type="datetime-local"
                    name="deadline"
                    defaultValue={due ? localTime(due) : ""}
                  />
                  <TextField
                    label="Add work block"
                    type="datetime-local"
                    name="start"
                  />
                  <Minutes name="minutes" initial={60} min={5} />
                  <div className="dash-tools">
                    <Button size="sm" variant="primary" type="submit">
                      Save
                    </Button>
                    <Button
                      size="sm"
                      variant="quiet"
                      onClick={() => setEditing("")}
                    >
                      Cancel
                    </Button>
                  </div>
                </form>
              )}
            </div>
          );
        })}
        more={projects
          .filter((p) => data.rows.get(p.id)?.data?.nextCursor)
          .map((p) => (
            <Button
              key={p.id}
              size="sm"
              variant="quiet"
              onClick={() => project(p.id, "tasks")}
            >
              All items · {p.name}
            </Button>
          ))}
      />
      {!creating && projects.length > 0 && (
        <AddButton label="Add action item" onClick={() => setCreating(true)} />
      )}
    </>
  );
}
