import { useContext, useState } from "react";
import { ReviewSaveState, useSettingsOperation } from "./SaveState";
import { confirmDialog } from "../DialogService";
import Button from "../../ui/Button";
import ExternalLink from "../../ui/ExternalLink";
import TextField from "../../ui/TextField";

/** `value` only says whether a key is saved. A saved key reaches the renderer as
 *  an opaque marker, which must never become part of what is typed here.
 *  Removing a saved key asks first, because it can't be undone. */
export default function CredentialField({
  label,
  value,
  settingKey,
  onSave,
  keyUrl,
}: {
  /** Sentence case, such as "Anthropic API key". */
  label: string;
  value: string;
  settingKey?: string;
  onSave: (value: string) => void;
  /** The provider's own page for creating a key, shown as "Get an API key". */
  keyUrl?: string;
}) {
  const persistence = useContext(ReviewSaveState);
  const pending =
    settingKey && persistence.pendingCredentials?.includes(settingKey);
  const [editing, setEditing] = useState(!value);
  const [draft, setDraft] = useState("");
  useSettingsOperation({ dirty: draft !== "" });
  const finish = (saved?: string) => {
    if (saved !== undefined) onSave(saved);
    setDraft("");
    setEditing(false);
  };
  const remove = async () => {
    if (
      await confirmDialog(
        "Requests that use this key stop until you add another one. This can’t be undone.",
        {
          title: `Remove the saved ${label}?`,
          confirmLabel: "Remove key",
          destructive: true,
        },
      )
    )
      finish("");
  };
  const getKey = keyUrl && (
    <ExternalLink url={keyUrl}>Get an API key</ExternalLink>
  );
  return (
    <div className="settings-credential">
      {editing ? (
        <>
          <div className="settings-credential-entry">
            <TextField
              id={`credential-${label.replaceAll(" ", "-")}`}
              label={label}
              type="password"
              className="flex-1"
              value={draft}
              placeholder={value ? "Enter a new key" : undefined}
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => setDraft(event.target.value)}
            />
            <Button
              variant="primary"
              aria-label={`Save ${label}`}
              disabled={!draft.trim()}
              onClick={() => finish(draft.trim())}
            >
              Save
            </Button>
            {(value || draft) && (
              <Button onClick={() => finish()}>Cancel</Button>
            )}
            {value && (
              <Button
                aria-label={`Remove ${label}`}
                onClick={() => void remove()}
              >
                Remove
              </Button>
            )}
          </div>
          <p className="settings-row-description">Stored encrypted. {getKey}</p>
        </>
      ) : (
        <div className="settings-credential-summary">
          <span>
            {pending
              ? persistence.error
                ? "API key change could not be saved"
                : "Saving API key change…"
              : value
                ? "API key saved"
                : settingKey === "local_api_key"
                  ? "No API key · optional"
                  : "No API key"}
          </span>
          {pending && persistence.error && (
            <Button onClick={persistence.retry}>Retry key change</Button>
          )}
          <Button
            aria-label={`${value ? "Edit" : "Add"} ${label}`}
            onClick={() => setEditing(true)}
          >
            {value ? "Edit" : "Add"}
          </Button>
        </div>
      )}
    </div>
  );
}
