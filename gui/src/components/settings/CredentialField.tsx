import { useContext, useState } from "react";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import { inputClass } from "./controls";
import { ReviewSaveState, useSettingsOperation } from "./SaveState";
import { confirmDialog } from "../DialogService";
import Button from "../../ui/Button";

/** `value` only says whether a key is saved. A saved key reaches the renderer as
 *  an opaque marker, which must never become part of what is typed here.
 *  Removing a saved key asks first, because it can't be undone. */
export default function CredentialField({
  label,
  value,
  settingKey,
  onSave,
  optional = false,
  keyUrl,
}: {
  /** Sentence case, such as "Claude API key". */
  label: string;
  value: string;
  settingKey?: string;
  onSave: (value: string) => void;
  optional?: boolean;
  /** The provider's own page for creating a key, shown as "Get an API key". */
  keyUrl?: string;
}) {
  const persistence = useContext(ReviewSaveState);
  const pending =
    settingKey && persistence.pendingCredentials?.includes(settingKey);
  const [editing, setEditing] = useState(!value);
  const [draft, setDraft] = useState("");
  useSettingsOperation({ dirty: draft !== "" });
  const [linkError, setLinkError] = useState("");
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
    <>
      <button
        type="button"
        className="underline hover:text-ink"
        onClick={() => {
          setLinkError("");
          void openUrl(keyUrl).catch(() =>
            setLinkError("Couldn’t open the provider’s key page."),
          );
        }}
      >
        Get an API key <span aria-hidden="true">↗</span>
      </button>
      {linkError && (
        <span role="alert" className="block text-danger">
          {linkError}
        </span>
      )}
    </>
  );
  return (
    <div className="settings-credential">
      {editing ? (
        <>
          <label
            className="settings-row-label"
            htmlFor={`credential-${label.replaceAll(" ", "-")}`}
          >
            {label}
          </label>
          <div className="settings-credential-entry">
            <input
              id={`credential-${label.replaceAll(" ", "-")}`}
              aria-label={label}
              type="password"
              className={inputClass}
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
          <p className="settings-row-description">
            {optional ? "Only needed if your server requires a key. " : ""}
            Stored encrypted. {getKey}
          </p>
        </>
      ) : (
        <div className="settings-credential-summary">
          <span>
            {pending
              ? persistence.error
                ? "API key change could not be saved"
                : "Saving API key change…"
              : value
                ? "API key saved · encrypted"
                : optional
                  ? "No API key · optional"
                  : "No API key saved"}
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
