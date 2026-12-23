import { useState } from "react";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import {
  PANGRAM_KEYS_URL,
  pangramClient,
  type PangramAccount,
} from "../lib/pangramClient";
import { workbenchErrorMessage } from "../lib/workbenchError";
import Button from "../ui/Button";
import Dialog from "../ui/Dialog";
import TextField from "../ui/TextField";

/** Pastes a Pangram API key. Pangram has to accept the key before it is saved,
 *  so a failed try leaves an earlier key in place. Settings opens this; a
 *  review that needs Pangram can open it too. */
export default function PangramConnectDialog({
  replacing = false,
  onClose,
  onConnected,
}: {
  /** A key is already saved. */
  replacing?: boolean;
  onClose: () => void;
  onConnected: (account: PangramAccount) => void;
}) {
  const [key, setKey] = useState("");
  const [connecting, setConnecting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const connect = async () => {
    if (!key.trim() || connecting) return;
    setConnecting(true);
    setError(null);
    try {
      onConnected(await pangramClient.connect(key.trim()));
    } catch (caught) {
      setError(workbenchErrorMessage(caught));
      setConnecting(false);
    }
  };
  return (
    <Dialog
      open
      size="sm"
      title={replacing ? "Change Pangram key" : "Connect Pangram"}
      onClose={onClose}
      dismissible={!connecting}
      onSubmit={(event) => {
        event.preventDefault();
        void connect();
      }}
      footer={
        <>
          <Button disabled={connecting} onClick={onClose}>
            Cancel
          </Button>
          <Button
            type="submit"
            variant="primary"
            disabled={!key.trim() || connecting}
          >
            {connecting ? "Connecting…" : "Connect"}
          </Button>
        </>
      }
    >
      <TextField
        label="Pangram API key"
        type="password"
        autoComplete="off"
        spellCheck={false}
        value={key}
        disabled={connecting}
        error={error ?? undefined}
        help={
          <>
            Stored encrypted.{" "}
            <button
              type="button"
              className="underline hover:text-ink"
              onClick={() =>
                void openUrl(PANGRAM_KEYS_URL).catch(() =>
                  setError("Couldn’t open Pangram’s website."),
                )
              }
            >
              Get an API key <span aria-hidden="true">↗</span>
            </button>
          </>
        }
        onChange={(event) => setKey(event.target.value)}
      />
    </Dialog>
  );
}
