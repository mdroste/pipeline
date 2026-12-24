/** A schedule's runs, newest first. Choosing one opens its details. */
import { useEffect, useState } from "react";
import { taskClient } from "../../lib/taskClient";
import type { TaskSummary } from "../../lib/taskTypes";
import { taskTime } from "../../lib/taskPresentation";
import Button from "../../ui/Button";
import { Status } from "./shared";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** The backend returns runs in pages of this size. */
const PAGE = 20;

export default function PastRuns({
  scheduleId,
  revision,
  onOpen,
}: {
  scheduleId: string;
  /** Changes when the newest run does, so the list reads again. */
  revision: string;
  onOpen: (id: string) => void;
}) {
  const [runs, setRuns] = useState<TaskSummary[] | null>(null);
  const [more, setMore] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    void taskClient
      .scheduleRuns(scheduleId)
      .then((page) => {
        if (!live) return;
        setRuns(page);
        setMore(page.length === PAGE);
      })
      .catch((cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      });
    return () => {
      live = false;
    };
  }, [scheduleId, revision]);
  if (error) return <p role="alert">{error}</p>;
  if (!runs) return <p className="task-muted">Loading runs…</p>;
  if (!runs.length) return <p className="task-muted">No runs yet.</p>;
  return (
    <div className="task-past-runs">
      <ul aria-label="Past runs">
        {runs.map((run) => (
          <li key={run.id}>
            <button type="button" onClick={() => onOpen(run.id)}>
              <time dateTime={new Date(run.createdAt * 1000).toISOString()}>
                {taskTime(run.createdAt)}
              </time>
              <Status state={run.state} />
              {run.reason && run.state !== "finished" && (
                <span className="task-muted">{run.reason}</span>
              )}
            </button>
          </li>
        ))}
      </ul>
      {more && (
        <Button
          size="sm"
          onClick={() =>
            void taskClient
              .scheduleRuns(scheduleId, runs.length)
              .then((page) => {
                setRuns([...runs, ...page]);
                setMore(page.length === PAGE);
              })
              .catch((cause) => setError(workbenchErrorMessage(cause)))
          }
        >
          Show more
        </Button>
      )}
    </div>
  );
}
