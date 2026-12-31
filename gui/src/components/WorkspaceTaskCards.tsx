import { useEffect, useState } from "react";
import { listenNative } from "../lib/nativeEvents";
import { taskClient } from "../lib/taskClient";
import { type TaskProposal, type TaskSummary } from "../lib/taskTypes";
import ListRow from "../ui/ListRow";
import Notice from "../ui/Notice";
import { workbenchErrorMessage } from "../lib/workbenchError";
export default function WorkspaceTaskCards({
  sessionId,
  onOpen,
}: {
  sessionId: string;
  onOpen: (id: string) => void;
}) {
  const [proposals, setProposals] = useState<TaskProposal[]>([]);
  const [error, setError] = useState("");
  const [tasks, setTasks] = useState<TaskSummary[]>([]);
  useEffect(() => {
    let alive = true;
    let timer: ReturnType<typeof setTimeout> | null = null;
    const refresh = () => {
      void taskClient
        .proposals(sessionId)
        .then((v) => {
          if (alive) setProposals(v);
        })
        .catch(() => {});
      void taskClient
        .list("session", sessionId)
        .then((rows) => {
          if (alive) setTasks(rows.slice(0, 4));
        })
        .catch(() => {});
    };
    refresh();
    const unlisten = listenNative("tasks:changed", () => {
      if (!timer)
        timer = setTimeout(() => {
          timer = null;
          if (alive) refresh();
        }, 250);
    });
    const turns = listenNative("workbench:event", (e) => {
      if (e.payload.kind === "turnCompleted") refresh();
    });
    return () => {
      alive = false;
      void turns.then((f) => f());
      if (timer) clearTimeout(timer);
      void unlisten.then((f) => f());
    };
  }, [sessionId]);
  return tasks.length || proposals.length || error ? (
    <div role="group" className="ui-list" aria-label="Conversation automations">
      {error && (
        <Notice role="alert" tone="error">
          {error}
        </Notice>
      )}
      {proposals.map((p) => (
        <ListRow
          key={p.id}
          title={p.chain.name}
          meta="Suggested automation"
          onClick={() => {
            void taskClient
              .prepareProposal(sessionId, p.id)
              .then((run) => onOpen(run.id))
              .catch((e) => setError(workbenchErrorMessage(e)));
          }}
        />
      ))}
      {tasks.map((task) => (
        <ListRow
          key={task.id}
          title={task.name}
          state={task.state}
          onClick={() => onOpen(task.id)}
        />
      ))}
    </div>
  ) : null;
}
