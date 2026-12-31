/** A schedule's runs, newest first. Choosing one opens its details. */
import { useEffect, useState } from "react";
import { taskClient } from "../../lib/taskClient";
import type { TaskSummary } from "../../lib/taskTypes";
import { taskTime } from "../../lib/taskPresentation";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import ListRow from "../../ui/ListRow";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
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
  if (error)
    return (
      <Notice variant="inline" tone="error" role="alert">
        {error}
      </Notice>
    );
  if (!runs) return <Spinner inline label="Loading runs…" />;
  if (!runs.length) return <EmptyState compact title="No runs yet." />;
  return (
    <div className="task-past-runs">
      <ul aria-label="Past runs" className="ui-list">
        {runs.map((run) => (
          <li key={run.id}>
            <ListRow
              title={
                <time dateTime={new Date(run.createdAt * 1000).toISOString()}>
                  {taskTime(run.createdAt)}
                </time>
              }
              meta={run.state !== "finished" && run.reason}
              state={run.state}
              onClick={() => onOpen(run.id)}
            />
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
