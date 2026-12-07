// A session note: one day's journal drafted as a short handoff note. The
// researcher edits it before saving; nothing is saved unasked.

import { useEffect, useState } from "react";
import { appEvents } from "../../../lib/appEvents";
import type { JournalDay } from "../../../lib/project-map/journal";
import { sessionNote } from "../../../lib/project-map/sessionNote";
import { useProjectEnvironment } from "../../../lib/projectEnvironment";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import OverviewDialog from "../OverviewDialog";
import "./ProjectTools.css";

export default function SessionNoteDialog({
  workspaceId,
  day,
  onClose,
}: {
  workspaceId: string;
  /** The day to draft from; null when closed. */
  day: JournalDay | null;
  onClose: () => void;
}) {
  const { researchClient } = useProjectEnvironment();
  const [text, setText] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    if (!day) return;
    setText(sessionNote(day));
    setError(null);
  }, [day]);
  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      await researchClient.createNote({
        workspaceId,
        paperId: null,
        kind: "handoff",
        body: text.trim(),
        state: "accepted",
        origin: `Session note from the journal for ${day?.label ?? "a day"}`,
        pinned: false,
        operationId: `session-note-${crypto.randomUUID()}`,
      });
      appEvents.emit("project-notes-changed", { workspaceId });
      onClose();
    } catch (cause) {
      setError(workbenchErrorMessage(cause));
    } finally {
      setBusy(false);
    }
  };
  return (
    <OverviewDialog
      title={`Session note for ${day?.label ?? ""}`}
      open={day !== null}
      onClose={onClose}
      error={error}
      onDismissError={() => setError(null)}
      busy={busy}
    >
      <div className="session-note">
        <p>
          Drafted from this day’s journal. Edit it, add what comes next, and
          save it to Notes as a handoff note for the next session.
        </p>
        <textarea
          className="ui-input"
          aria-label="Session note"
          rows={10}
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
        <div className="flex gap-2">
          <button
            type="button"
            className="ui-button ui-button--primary"
            disabled={busy || !text.trim()}
            onClick={() => void save()}
          >
            Save to Notes
          </button>
          <button type="button" className="ui-button" onClick={onClose}>
            Cancel
          </button>
        </div>
      </div>
    </OverviewDialog>
  );
}
