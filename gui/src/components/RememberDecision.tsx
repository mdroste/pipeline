import { useEffect, useId, useRef, useState } from "react";
import IconButton from "../ui/IconButton";
import Button from "../ui/Button";
import TextField from "../ui/TextField";
import { Icon } from "../ui/icons";
import { researchClient } from "../lib/workbench/researchClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { appEvents } from "../lib/appEvents";

/** Where a remembered decision came from, in words a researcher can use. */
export function decisionSource(conversationTitle?: string) {
  const title = conversationTitle?.trim();
  return title
    ? `From the conversation “${title}”.`
    : "From a project conversation.";
}

/** Deliberately curated memory: the transcript stays intact and acceptance is
 *  separate. The note names its conversation by title, not by internal IDs. */
export default function RememberDecision({
  workspaceId,
  conversationTitle,
  text,
  openRequest = 0,
}: {
  workspaceId: string;
  conversationTitle?: string;
  text: string;
  /** Rises each time the message's menu asks to remember it: opens the form. */
  openRequest?: number;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [status, setStatus] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const trigger = useRef<HTMLButtonElement>(null);
  const formId = useId();
  const close = () => {
    setDraft(null);
    requestAnimationFrame(() =>
      trigger.current?.focus({ preventScroll: true }),
    );
  };
  // Only a new request opens the form, not one made before this mounted.
  const seenRequest = useRef(openRequest);
  useEffect(() => {
    if (openRequest === seenRequest.current) return;
    seenRequest.current = openRequest;
    setDraft((current) => current ?? text);
    setStatus("");
    // After the menu has handed focus back to the message.
    requestAnimationFrame(() => field.current?.focus());
  }, [openRequest, text]);
  return (
    <>
      <IconButton
        ref={trigger}
        label="Remember this decision"
        size="sm"
        aria-expanded={draft !== null}
        aria-controls={draft !== null ? formId : undefined}
        disabled={saving}
        onClick={() => {
          if (draft !== null) close();
          else {
            setDraft(text);
            setStatus("");
            requestAnimationFrame(() => field.current?.focus());
          }
        }}
      >
        <Icon name="notes" className="h-4 w-4" />
      </IconButton>
      {draft !== null && (
        <form
          id={formId}
          className="workspace-decision-form space-y-2 text-ui-meta"
          onSubmit={(event) => {
            event.preventDefault();
            if (!draft.trim() || saving) return;
            setSaving(true);
            setStatus("");
            void researchClient
              .createNote({
                workspaceId,
                paperId: null,
                kind: "decision",
                body: `${draft.trim()}\n\n${decisionSource(conversationTitle)}`,
                state: "proposed",
                origin: "user",
                pinned: false,
                operationId: crypto.randomUUID(),
              })
              .then(() => {
                close();
                setStatus("Saved to suggested project notes for your review.");
                appEvents.emit("project-notes-changed", { workspaceId });
              })
              .catch((error) =>
                setStatus(
                  `Couldn’t save the note. ${workbenchErrorMessage(error)}`,
                ),
              )
              .finally(() => setSaving(false));
          }}
        >
          <TextField
            ref={field}
            multiline
            label="Decision to remember"
            inputClassName="block w-full"
            rows={4}
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            disabled={saving}
          />
          <div className="flex gap-2">
            <Button
              type="submit"
              variant="primary"
              size="sm"
              disabled={saving || !draft.trim()}
            >
              {saving ? "Saving…" : "Save proposed note"}
            </Button>
            <Button size="sm" disabled={saving} onClick={close}>
              Cancel
            </Button>
          </div>
        </form>
      )}
      {status && (
        <p className="workspace-decision-status text-ui-meta" role="status">
          {status}
        </p>
      )}
    </>
  );
}
