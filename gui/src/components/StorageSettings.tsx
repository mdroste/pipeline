import { useEffect, useState } from "react";
import { storageClient, type StorageLocation } from "../lib/storageClient";
import { displayPath } from "../lib/displayPath";
import { open } from "@tauri-apps/plugin-dialog";
import ReportIssueLink from "./ReportIssueLink";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { Button, Notice, Skeleton, TextField } from "../ui";
import { SectionHeader } from "./settings/controls";

/** Settings → Data & Storage → Research data folder. A change takes effect
 * after a restart, so the restart notice appears only once one is pending. */
export default function StorageSettings({
  onSavingChange,
}: {
  onSavingChange: (saving: boolean) => void;
}) {
  const [location, setLocation] = useState<StorageLocation | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let mounted = true;
    storageClient
      .location()
      .then((result) => {
        if (mounted) setLocation(result);
      })
      .catch((reason) => {
        if (mounted)
          setError(
            `Couldn’t read the research data folder: ${workbenchErrorMessage(reason)}`,
          );
      });
    return () => {
      mounted = false;
    };
  }, []);

  async function changeFolder(useDefault = false) {
    if (!location || busy) return;
    setBusy(true);
    setError(null);
    onSavingChange(true);
    try {
      const directory = useDefault
        ? location.defaultDirectory
        : await open({
            title: "Choose Pipeline research data folder",
            directory: true,
            multiple: false,
            defaultPath: location.configuredDirectory,
          });
      if (typeof directory === "string") {
        setLocation(await storageClient.setDirectory({ directory }));
      }
    } catch (reason) {
      setError(`Couldn’t change the folder: ${workbenchErrorMessage(reason)}`);
    } finally {
      setBusy(false);
      onSavingChange(false);
    }
  }

  return (
    <section
      id="general-storage"
      tabIndex={-1}
      className="settings-card settings-anchor"
      aria-labelledby="storage-heading"
    >
      <div id="storage-heading">
        <SectionHeader
          title="Research data folder"
          description="Stores projects, reviews, automations, and activity. Sign-ins, preferences, tools, and caches stay on this computer. Takes effect after you restart Pipeline."
        />
      </div>
      {location ? (
        <div className="mt-4 space-y-3">
          <TextField
            id="research-data-folder"
            label={
              location.restartRequired
                ? "Folder after restart"
                : "Current folder"
            }
            readOnly
            value={displayPath(location.configuredDirectory)}
          />
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              disabled={busy}
              onClick={() => void changeFolder()}
            >
              {busy ? "Saving…" : "Choose folder…"}
            </Button>
            <Button
              size="sm"
              disabled={
                busy ||
                (location.configuredDirectory === location.defaultDirectory &&
                  !location.error)
              }
              onClick={() => void changeFolder(true)}
            >
              Use default folder
            </Button>
            <Button
              size="sm"
              disabled={busy || !location.activeDirectory || !!location.error}
              onClick={() => {
                void storageClient
                  .openDirectory()
                  .catch((reason) =>
                    setError(
                      `Couldn’t open the folder: ${workbenchErrorMessage(reason)}`,
                    ),
                  );
              }}
            >
              Open current folder
            </Button>
          </div>
          {location.restartRequired && (
            <Notice role="status">
              <p>Saved. Quit and reopen Pipeline to use this folder.</p>
              {location.activeDirectory && (
                <p className="break-all">
                  Until then, data is saved in{" "}
                  {displayPath(location.activeDirectory)}.
                </p>
              )}
            </Notice>
          )}
        </div>
      ) : (
        !error && (
          <Skeleton
            label="Loading storage settings…"
            lines={2}
            className="mt-4"
          />
        )
      )}
      {(error || location?.error) && (
        <Notice tone="error" role="alert" className="mt-3">
          {error || location?.error}
          <ReportIssueLink />
        </Notice>
      )}
      <p className="settings-row-description mt-4">
        Pipeline doesn’t move your data when you change folders. An empty folder
        starts a new library. To return to earlier data, choose its folder
        again.
      </p>
      <details className="settings-disclosure mt-1">
        <summary>Using Dropbox or another sync service</summary>
        <p className="settings-row-description mt-2">
          Keep the live research data folder local. Use Dropbox sync below to
          synchronize portable project and conversation data through a separate
          folder. Don’t point two running copies of Pipeline at the same live
          database in Dropbox.
        </p>
      </details>
    </section>
  );
}
