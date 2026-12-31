import { useEffect, useState } from "react";
import { storageClient, type StorageLocation } from "../lib/storageClient";
import { displayPath } from "../lib/displayPath";
import { open } from "@tauri-apps/plugin-dialog";
import { couldnt } from "../lib/workbenchError";
import { Button, Fold, Notice, Skeleton, TextField } from "../ui";
import { SectionHeader, SettingsCard } from "./settings/controls";

/** Settings → Data and storage → Research data folder. A change takes effect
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
        if (mounted) setError(couldnt("read the research data folder", reason));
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
      setError(couldnt("change the folder", reason));
    } finally {
      setBusy(false);
      onSavingChange(false);
    }
  }

  return (
    <SettingsCard id="general-storage">
      <SectionHeader
        title="Research data folder"
        description="Stores projects, reviews, automations, and activity."
      />
      {location ? (
        <div className="mt-4 space-y-3">
          <TextField
            id="research-data-folder"
            label={
              location.restartRequired
                ? "Folder after restart"
                : "Current folder"
            }
            help="Pipeline doesn’t move your data when you change folders."
            readOnly
            value={displayPath(location.configuredDirectory)}
          />
          <div className="flex flex-wrap gap-2">
            <Button disabled={busy} onClick={() => void changeFolder()}>
              {busy ? "Saving…" : "Choose folder…"}
            </Button>
            <Button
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
              disabled={busy || !location.activeDirectory || !!location.error}
              onClick={() => {
                void storageClient
                  .openDirectory()
                  .catch((reason) =>
                    setError(couldnt("open the folder", reason)),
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
        </Notice>
      )}
      <Fold title="Using Dropbox or another sync service" className="mt-3">
        <p className="settings-row-description">
          Keep the live research data folder local. Use Dropbox sync below to
          synchronize portable project and conversation data through a separate
          folder. Don’t point two running copies of Pipeline at the same live
          database in Dropbox.
        </p>
      </Fold>
    </SettingsCard>
  );
}
