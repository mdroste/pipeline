// New conversation with these sources: starts one that has the sources chosen
// here and none of this conversation's messages or edit permission.
import { useState } from "react";
import useLoaded from "../../hooks/useLoaded";
import { deskClient, operation } from "../../lib/deskClient";
import { programClient } from "../../lib/programClient";
import { couldnt } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Spinner from "../../ui/Spinner";
import TextField from "../../ui/TextField";
import { SOURCE_ROLES, sourceKey, useSourceTitles } from "./composerSources";

export default function ConversationFromSources({
  sessionId,
  workspaceId,
  onStarted,
  onClose,
}: {
  sessionId: string;
  workspaceId: string;
  /** Opens the new conversation, once this has closed. */
  onStarted: (sessionId: string) => void;
  onClose: () => void;
}) {
  const { value, error: unread } = useLoaded(sessionId, () =>
    deskClient.context(sessionId),
  );
  const sources = value?.items ?? [];
  const title = useSourceTitles(workspaceId, sources);
  const [name, setName] = useState("New conversation");
  // Every source starts chosen, so this keeps the ones that were cleared.
  const [cleared, setCleared] = useState<ReadonlySet<string>>(new Set());
  const [starting, setStarting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const chosen = sources.filter((item) => !cleared.has(sourceKey(item.object)));
  const start = async () => {
    setStarting(true);
    setError(null);
    try {
      const { session } = await programClient.queue(sessionId, {
        action: "branch",
        title: name.trim(),
        items: chosen,
        operationId: operation(),
      });
      onClose();
      onStarted(session.id);
    } catch (cause) {
      setError(couldnt("start the conversation", cause));
      setStarting(false);
    }
  };
  return (
    <Dialog
      open
      onClose={onClose}
      dismissible={!starting}
      title="New conversation with these sources"
      description="It starts read only and without this conversation’s messages."
      bodyClassName="space-y-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (!starting && chosen.length && name.trim()) void start();
      }}
      footer={
        <>
          <Button disabled={starting} onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            disabled={starting || !chosen.length || !name.trim()}
          >
            {starting ? "Starting…" : "Start conversation"}
          </Button>
        </>
      }
    >
      {unread ? (
        <Notice tone="error" role="alert">
          Couldn’t load the sources. {unread}
        </Notice>
      ) : !value ? (
        <Spinner label="Loading the sources…" />
      ) : sources.length ? (
        <>
          <TextField
            label="Title"
            value={name}
            disabled={starting}
            onChange={(event) => setName(event.target.value)}
          />
          <fieldset className="space-y-2" disabled={starting}>
            <legend className="ui-field-label">Sources</legend>
            {sources.map((item) => {
              const key = sourceKey(item.object);
              return (
                <Checkbox
                  key={key}
                  label={title(item)}
                  description={
                    item.role === "source" ? undefined : SOURCE_ROLES[item.role]
                  }
                  checked={!cleared.has(key)}
                  onChange={(checked) =>
                    setCleared((old) => {
                      const next = new Set(old);
                      if (checked) next.delete(key);
                      else next.add(key);
                      return next;
                    })
                  }
                />
              );
            })}
          </fieldset>
        </>
      ) : (
        <p className="text-ink-muted">
          This conversation has no sources yet. Add one with + beside the
          message box.
        </p>
      )}
      {error && (
        <Notice tone="error" role="alert">
          {error}
        </Notice>
      )}
    </Dialog>
  );
}
