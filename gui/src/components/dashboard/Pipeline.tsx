/** Paper pipeline: each project's paper by stage, with its journal, how long
 * it has been in the stage, and a revision date. The details belong to the
 * project's settings record and are saved through its own saveHome
 * operation, read fresh with its revision; the Dashboard keeps no copy. */
import { useState } from "react";
import Button from "../../ui/Button";
import Select from "../../ui/Select";
import { Icon } from "../../ui/icons";
import { appEvents } from "../../lib/appEvents";
import { projectClient } from "../../lib/projectClient";
import {
  submissionStages,
  type Submission,
  type SubmissionStage,
} from "../../lib/projectIndex";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { List, Row, type Props } from "./Rows";
import { limitOf } from "./layout";
import { countdown, dayLabel, dayOf, daysUntil, ymd } from "./days";

const order = Object.keys(submissionStages) as SubmissionStage[];

export default function Pipeline({ tile, projects }: Props) {
  const [editing, edit] = useState<string | null>(null);
  const staged = projects
    .filter((p) => p.submission)
    .sort(
      (a, b) =>
        order.indexOf(a.submission!.stage) -
          order.indexOf(b.submission!.stage) || a.name.localeCompare(b.name),
    );
  const unstaged = projects.filter((p) => !p.submission);
  const now = Date.now();
  return (
    <>
      {editing && (
        <PaperForm
          key={editing}
          projects={editing === "new" ? unstaged : projects}
          projectId={editing === "new" ? "" : editing}
          close={() => edit(null)}
        />
      )}
      <List
        pending={false}
        projects={projects}
        limit={limitOf(tile)}
        empty="No papers in the pipeline."
        rows={staged.map((p) => {
          const s = p.submission!;
          const since = dayOf(s.stageSince ?? s.submittedOn ?? "");
          const due = s.dueOn ? dayOf(s.dueOn) : null;
          const submitted = s.submittedOn ? dayOf(s.submittedOn) : null;
          return (
            <Row
              key={p.id}
              title={p.name}
              meta={[
                submissionStages[s.stage],
                s.journal,
                submitted && "Submitted " + dayLabel(submitted),
              ]
                .filter(Boolean)
                .join(" · ")}
              status={
                due ? (
                  <span
                    className={
                      daysUntil(due, now) < 0 ? "dash-overdue" : "dash-meta"
                    }
                  >
                    Revision {countdown(due, now).toLowerCase()}
                  </span>
                ) : since ? (
                  <span className="dash-meta">
                    {Math.max(0, -daysUntil(since, now))} days
                  </span>
                ) : undefined
              }
              onClick={() => edit(p.id)}
            />
          );
        })}
        more={
          !editing &&
          unstaged.length > 0 && (
            <Button size="sm" variant="quiet" onClick={() => edit("new")}>
              <Icon name="plus" size="md" />
              Add a paper
            </Button>
          )
        }
      />
    </>
  );
}

function PaperForm({
  projects,
  projectId,
  close,
}: {
  projects: Props["projects"];
  projectId: string;
  close: () => void;
}) {
  const [chosen, choose] = useState(projectId);
  const current = projects.find((p) => p.id === chosen);
  const saved = current?.submission;
  const [stage, setStage] = useState<SubmissionStage>(
    saved?.stage ?? "submitted",
  );
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function save(next: Submission | null) {
    if (!current) return;
    setBusy(true);
    setError("");
    try {
      const home = await projectClient.home(current.id);
      await projectClient.mutate(current.id, {
        action: "saveHome",
        expectedRevision: home.settings.revision,
        settings: { ...home.settings.body, submission: next },
      });
      appEvents.emit("projects-changed", {});
      close();
    } catch (e) {
      setError(workbenchErrorMessage(e));
      setBusy(false);
    }
  }
  return (
    <form
      className="dash-detail"
      onSubmit={(e) => {
        e.preventDefault();
        const data = new FormData(e.currentTarget);
        const day = (name: string) => String(data.get(name) || "") || null;
        void save({
          stage,
          journal: String(data.get("journal") ?? "").trim(),
          submittedOn: day("submitted"),
          dueOn: day("due"),
          stageSince:
            saved?.stage === stage
              ? (saved.stageSince ?? null)
              : ymd(Date.now()),
        });
      }}
    >
      {!projectId && (
        <Select
          label="Paper project"
          placeholder="Project"
          value={chosen}
          options={projects.map((p) => ({ value: p.id, label: p.name }))}
          onChange={choose}
        />
      )}
      <Select
        label="Stage"
        value={stage}
        options={Object.entries(submissionStages).map(([value, label]) => ({
          value: value as SubmissionStage,
          label,
        }))}
        onChange={setStage}
      />
      <input
        className="ui-input"
        name="journal"
        aria-label="Journal"
        placeholder="Journal"
        maxLength={200}
        defaultValue={saved?.journal}
      />
      <label>
        Submitted{" "}
        <input
          className="ui-input"
          type="date"
          name="submitted"
          defaultValue={saved?.submittedOn ?? ""}
        />
      </label>
      <label>
        Revision due{" "}
        <input
          className="ui-input"
          type="date"
          name="due"
          defaultValue={saved?.dueOn ?? ""}
        />
      </label>
      {error && (
        <p className="dash-error" role="alert">
          {error}
        </p>
      )}
      <div className="dash-tools">
        <Button
          size="sm"
          variant="primary"
          type="submit"
          disabled={busy || !current}
        >
          Save
        </Button>
        <Button size="sm" variant="quiet" onClick={close}>
          Cancel
        </Button>
        {saved && (
          <Button
            size="sm"
            variant="quiet"
            disabled={busy}
            onClick={() => void save(null)}
          >
            Remove from pipeline
          </Button>
        )}
      </div>
    </form>
  );
}
