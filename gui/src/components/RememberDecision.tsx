import { useEffect, useRef, useState, type RefObject } from "react";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import TextField from "../ui/TextField";
import { researchClient } from "../lib/workbench/researchClient";
import { couldnt } from "../lib/workbenchError";
import { appEvents } from "../lib/appEvents";

/** Where a remembered decision came from, in words a researcher can use. */
function decisionSource(conversationTitle?: string) {
  const title = conversationTitle?.trim();
  return title
    ? `From the conversation “${title}”.`
    : "From a project conversation.";
}

/** Deliberately curated memory: the transcript stays intact and acceptance is
 *  separate. The note names its conversation by title, not by internal IDs.
 *  A message's menus open the form, which shows under the message. */
export default function RememberDecision({
  workspaceId,
  conversationTitle,
  text,
  openRequest = 0,
  returnFocusRef,
}: {
  workspaceId: string;
  conversationTitle?: string;
  text: string;
  /** Rises each time a menu of the message asks to remember it. */
  openRequest?: number;
  /** Takes the focus when the form closes. */
  returnFocusRef?: RefObject<HTMLElement | null>;
}) {
  const [draft, setDraft] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  const close = () => {
    setDraft(null);
    requestAnimationFrame(() =>
      returnFocusRef?.current?.focus({ preventScroll: true }),
    );
  };
  // Only a new request opens the form, not one made before this mounted.
  const seenRequest = useRef(openRequest);
  useEffect(() => {
    if (openRequest === seenRequest.current) return;
    seenRequest.current = openRequest;
    setDraft((current) => current ?? text);
    setSaved(false);
    setError("");
    // After the menu has handed focus back to the message.
    requestAnimationFrame(() => field.current?.focus());
  }, [openRequest, text]);
  return (
    <>
      {draft !== null && (
        <form
          className="workspace-decision-form space-y-2 text-ui-meta"
          onSubmit={(event) => {
            event.preventDefault();
            if (!draft.trim() || saving) return;
            setSaving(true);
            setError("");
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
                setSaved(true);
                appEvents.emit("project-notes-changed", { workspaceId });
              })
              .catch((cause) => setError(couldnt("save the note", cause)))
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
      {(saved || error) && (
        <Notice
          role="status"
          tone={error ? "error" : "info"}
          variant="inline"
          className="workspace-decision-status"
        >
          {error || "Saved to suggested project notes for your review."}
        </Notice>
      )}
    </>
  );
}
