// A session note: one day's journal drafted as a short handoff note. The
// researcher edits it before saving; nothing is saved unasked.

import { useEffect, useState } from "react";
import { appEvents } from "../../../lib/appEvents";
import type { JournalDay } from "../../../lib/project-map/journal";
import { sessionNote } from "../../../lib/project-map/sessionNote";
import { useProjectEnvironment } from "../../../lib/projectEnvironment";
import { workbenchErrorMessage } from "../../../lib/workbenchError";
import Button from "../../../ui/Button";
import TextField from "../../../ui/TextField";
import OverviewDialog from "../OverviewDialog";

/** "today", or the day's name and date, inside a sentence. */
const named = (label: string) =>
  label === "Today" || label === "Yesterday" ? label.toLowerCase() : label;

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
      title={`Write a session note for ${named(day?.label ?? "")}`}
      description="Drafted from the day’s journal, and saved to Notes as a handoff note."
      open={day !== null}
      onClose={onClose}
      error={error}
      onDismissError={() => setError(null)}
      busy={busy}
      footer={
        <>
          <Button onClick={onClose}>Cancel</Button>
          <Button
            variant="primary"
            disabled={busy || !text.trim()}
            onClick={() => void save()}
          >
            Save to Notes
          </Button>
        </>
      }
    >
      <TextField
        multiline
        label="Session note"
        hideLabel
        rows={12}
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
    </OverviewDialog>
  );
}
