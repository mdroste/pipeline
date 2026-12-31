import { useEffect, useState } from "react";
import { cliToolsClient, type CliToolsStatus } from "../../lib/cliToolsClient";
import { SectionHeader, SettingsCard } from "./controls";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import TextField from "../../ui/TextField";
import { workbenchErrorMessage } from "../../lib/workbenchError";

export default function CommandLineSettings() {
  const [status, setStatus] = useState<CliToolsStatus | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    let live = true;
    void cliToolsClient.status().then(
      (next) => {
        if (live) setStatus(next);
      },
      (failure) => {
        if (live) setError(workbenchErrorMessage(failure));
      },
    );
    return () => {
      live = false;
    };
  }, []);
  const perform = async (action: () => Promise<CliToolsStatus>) => {
    setBusy(true);
    setError("");
    try {
      setStatus(await action());
    } catch (failure) {
      setError(workbenchErrorMessage(failure));
    } finally {
      setBusy(false);
    }
  };
  return (
    <SettingsCard id="command-line-tools">
      <SectionHeader
        title="Command-line tools"
        description="Install pipeline-cli to run Pipeline from a terminal or script."
      />
      {error && (
        <Notice tone="error" role="alert" className="mt-3">
          <p>{error}</p>
        </Notice>
      )}
      {status?.reason && (
        <p className="settings-row-description">{status.reason}</p>
      )}
      <div className="settings-actions mt-4">
        {!status ? (
          <Button
            disabled={busy}
            onClick={() => void perform(cliToolsClient.status)}
          >
            Check command status
          </Button>
        ) : (
          <>
            <Button
              disabled={busy || !status.available}
              onClick={() => void perform(cliToolsClient.install)}
            >
              {busy
                ? "Working…"
                : status.installed
                  ? "Repair command"
                  : "Install command"}
            </Button>
            {status.installed && (
              <Button
                disabled={busy}
                onClick={() => void perform(cliToolsClient.uninstall)}
              >
                Uninstall command
              </Button>
            )}
          </>
        )}
      </div>
      {status?.installed && (
        <div className="mt-4 space-y-3">
          <p role="status" className="settings-row-description">
            pipeline-cli installed.
          </p>
          <TextField
            label="Try it in a terminal"
            readOnly
            inputClassName="font-mono"
            value={status.command}
            onFocus={(event) => event.currentTarget.select()}
          />
          <TextField
            label="Enable pipeline-cli in this terminal"
            readOnly
            inputClassName="font-mono"
            value={status.terminal_setup}
            onFocus={(event) => event.currentTarget.select()}
          />
          <p className="settings-row-description">
            To keep the command available in new terminals, add its folder to
            your user PATH.
          </p>
        </div>
      )}
    </SettingsCard>
  );
}
