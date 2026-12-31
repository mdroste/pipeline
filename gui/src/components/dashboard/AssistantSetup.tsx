/** Set up a section's weekly Automation: choose the conversation it runs in,
 * which decides its project, model and permissions, then create it. */
import { useState } from "react";
import Button from "../../ui/Button";
import EmptyState from "../../ui/EmptyState";
import Notice from "../../ui/Notice";
import Select from "../../ui/Select";
import { taskClient } from "../../lib/taskClient";
import type { SessionChoice } from "../../lib/taskTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export default function AssistantSetup({
  label,
  projectIds,
  create,
}: {
  label: string;
  /** Offer only conversations in these projects; empty offers all. */
  projectIds: string[];
  create: (sessionId: string) => Promise<void>;
}) {
  const [sessions, setSessions] = useState<SessionChoice[] | null>(null);
  const [chosen, choose] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  async function open() {
    setError("");
    try {
      const all = await taskClient.sessions();
      setSessions(
        projectIds.length
          ? all.filter(
              (s) => s.workspaceId && projectIds.includes(s.workspaceId),
            )
          : all,
      );
    } catch (e) {
      setError(workbenchErrorMessage(e));
    }
  }
  async function save() {
    if (!chosen) return;
    setBusy(true);
    setError("");
    try {
      await create(chosen);
    } catch (e) {
      setError(workbenchErrorMessage(e));
      setBusy(false);
    }
  }
  const problem = error && (
    <Notice tone="error" variant="inline" role="alert">
      {error}
    </Notice>
  );
  if (!sessions)
    return (
      <>
        <Button size="sm" variant="quiet" onClick={() => void open()}>
          {label}
        </Button>
        {problem}
      </>
    );
  return (
    <div className="dash-detail">
      {sessions.length ? (
        <Select
          label="Conversation"
          placeholder="Choose a conversation"
          value={chosen}
          options={sessions.map((s) => ({
            value: s.id,
            label: s.workspaceName
              ? `${s.title} · ${s.workspaceName}`
              : s.title,
          }))}
          onChange={choose}
        />
      ) : (
        <EmptyState
          compact
          title="Start a conversation in this project first."
        />
      )}
      {problem}
      <div className="dash-tools">
        <Button
          size="sm"
          variant="primary"
          disabled={busy || !chosen}
          onClick={() => void save()}
        >
          Set up
        </Button>
        <Button
          size="sm"
          variant="quiet"
          disabled={busy}
          onClick={() => setSessions(null)}
        >
          Cancel
        </Button>
      </div>
    </div>
  );
}
