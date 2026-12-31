import { useEffect, useState } from "react";
import {
  creditAmount,
  PANGRAM_KEYS_URL,
  pangramClient,
  type PangramAccount,
} from "../../lib/pangramClient";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import Button from "../../ui/Button";
import ExternalLink from "../../ui/ExternalLink";
import Notice from "../../ui/Notice";
import SettingRow from "../../ui/SettingRow";
import { confirmDialog } from "../DialogService";
import PangramConnectDialog from "../PangramConnectDialog";
import { SectionHeader } from "./controls";

/** Settings → Reviews → Pangram: the account a Pangram Check uses. Opening it
 *  reads the credit left; nothing else is sent. */
export default function PangramSettings() {
  const [account, setAccount] = useState<PangramAccount | null>(null);
  const [reading, setReading] = useState(false);
  const [connecting, setConnecting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let live = true;
    setError(null);
    void (async () => {
      try {
        const saved = await pangramClient.account();
        if (!live) return;
        setAccount(saved);
        if (!saved.connected) return;
        setReading(true);
        const read = await pangramClient.credits();
        if (live) setAccount(read);
      } catch (caught) {
        if (live) setError(workbenchErrorMessage(caught));
      } finally {
        if (live) setReading(false);
      }
    })();
    return () => {
      live = false;
    };
  }, [attempt]);

  const remove = async () => {
    if (
      !(await confirmDialog("You’ll need the key again to use Pangram.", {
        title: "Remove the saved Pangram key?",
        confirmLabel: "Remove key",
        destructive: true,
      }))
    )
      return;
    try {
      setAccount(await pangramClient.disconnect());
      setError(null);
    } catch (caught) {
      setError(workbenchErrorMessage(caught));
    }
  };
  const connected = account?.connected === true;
  // A key that can't be read still has to be removable.
  const saved = connected || (account === null && error !== null);
  return (
    <>
      <SectionHeader title="Pangram" />
      {error && (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={() => setAttempt(attempt + 1)}>
              Retry
            </Button>
          }
        >
          {error}
        </Notice>
      )}
      <SettingRow
        label="API key"
        description={connected ? "API key saved" : undefined}
      >
        <Button
          disabled={account === null && error === null}
          onClick={() => setConnecting(true)}
        >
          {saved ? "Change…" : "Connect…"}
        </Button>
        {saved && <Button onClick={() => void remove()}>Remove</Button>}
      </SettingRow>
      {connected && (
        <SettingRow
          label="Credits"
          description={
            <span role="status">
              {account.credits !== null
                ? `${creditAmount(account.credits)} left`
                : reading
                  ? "Checking…"
                  : "Unknown"}
            </span>
          }
        >
          <ExternalLink url={PANGRAM_KEYS_URL} look="button">
            Add credits
          </ExternalLink>
        </SettingRow>
      )}
      {connecting && (
        <PangramConnectDialog
          replacing={saved}
          onClose={() => setConnecting(false)}
          onConnected={(next) => {
            setAccount(next);
            setError(null);
            setConnecting(false);
          }}
        />
      )}
    </>
  );
}
