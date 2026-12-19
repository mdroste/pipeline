import { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { taskClient } from "../lib/taskClient";
import { stateLabel } from "../lib/taskPresentation";
import { type TaskProposal, type TaskSummary } from "../lib/taskTypes";
import "./TasksPage.css";
import ReportIssueLink from "./ReportIssueLink";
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
    const unlisten = listen("tasks:changed", () => {
      if (!timer)
        timer = setTimeout(() => {
          timer = null;
          if (alive) refresh();
        }, 250);
    });
    const turns = listen(
      "workbench:event",
      (e: { payload: { kind?: string } }) => {
        if (e.payload.kind === "turnCompleted") refresh();
      },
    );
    return () => {
      alive = false;
      void turns.then((f) => f());
      if (timer) clearTimeout(timer);
      void unlisten.then((f) => f());
    };
  }, [sessionId]);
  return tasks.length || proposals.length || error ? (
    <div
      role="group"
      className="workspace-task-cards"
      aria-label="Conversation automations"
    >
      {error && (
        <Notice role="alert" tone="error">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
      {proposals.map((p) => (
        <button
          key={p.id}
          className="workspace-task-card"
          onClick={() => {
            void taskClient
              .prepareProposal(sessionId, p.id)
              .then((run) => onOpen(run.id))
              .catch((e) => setError(workbenchErrorMessage(e)));
          }}
        >
          <strong>{p.chain.name}</strong>
          <span>Open suggested automation</span>
        </button>
      ))}
      {tasks.map((task) => (
        <button
          key={task.id}
          className="workspace-task-card"
          onClick={() => onOpen(task.id)}
        >
          <strong>{task.name}</strong>
          <span>{stateLabel(task.state)}</span>
          <span aria-hidden="true">↗</span>
        </button>
      ))}
    </div>
  ) : null;
}
