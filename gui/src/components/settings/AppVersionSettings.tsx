import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { updateClient } from "../../lib/updateClient";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-shell";
import type { UpdateInfo, UpdateStatus } from "../../lib/updateTypes";
import { dateTimeLabel } from "../../lib/time";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import { SectionHeader, SettingsCard, Toggle } from "./controls";
import ReportIssueLink from "../ReportIssueLink";
import { workbenchErrorMessage } from "../../lib/workbenchError";

const REPOSITORY = "https://github.com/mdroste/pipeline";

/** Settings → About Pipeline: one card with the installed version, app
 *  updates, and licenses. Help's footer links here instead of repeating it. */
export default function AppVersionSettings() {
  const [attempt, setAttempt] = useState(0);
  const [versionError, setVersionError] = useState("");
  const [versionLoading, setVersionLoading] = useState(true);
  const [version, setVersion] = useState("");
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [updateStatus, setUpdateStatus] = useState<UpdateStatus | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  useEffect(() => {
    let live = true;
    setVersionLoading(true);
    setVersionError("");
    getVersion()
      .then(
        (value) => {
          if (live) setVersion(value);
        },
        (error) => {
          if (live) setVersionError(workbenchErrorMessage(error));
        },
      )
      .finally(() => {
        if (live) setVersionLoading(false);
      });
    updateClient
      .status()
      .then((v) => {
        if (live) setUpdateStatus(v ?? null);
      })
      .catch(() => {});
    // The update banner can change this preference too.
    const stopListening = listen<UpdateStatus>("update-status", (event) => {
      if (live) setUpdateStatus(event.payload);
    }).catch(() => null);
    return () => {
      live = false;
      void stopListening.then((stop) => stop?.());
    };
  }, [attempt]);
  // A fresh manual result takes precedence over the saved one.
  const known = update ?? updateStatus?.info ?? null;
  const checkedAt = known?.checked_at ?? updateStatus?.last_checked_at ?? null;
  const openPage = (url: string) =>
    void open(url).catch(() => setError("Couldn’t open the page."));
  // The banner at the top of the window shows progress and the restart.
  const installUpdate = async () => {
    setError("");
    try {
      await updateClient.startInstall();
    } catch (failure) {
      setError(
        typeof failure === "string" && failure
          ? failure
          : "Couldn’t start the update. Retry in a moment.",
      );
    }
  };
  const saveAutomatic = async (enabled: boolean) => {
    setError("");
    try {
      setUpdateStatus(await updateClient.setAutomatic({ enabled }));
    } catch {
      setError("Couldn’t save the update setting. Retry in a moment.");
    }
  };
  return (
    <SettingsCard id="app-version">
      <SectionHeader
        title="Version & updates"
        description={
          versionLoading
            ? "Loading version…"
            : versionError
              ? "Couldn’t read the version."
              : `Pipeline ${version}`
        }
      />
      {versionError && !versionLoading && (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={() => setAttempt((value) => value + 1)}>
              Retry
            </Button>
          }
        >
          <p>{versionError}</p>
        </Notice>
      )}
      {updateStatus && (
        <Toggle
          label="Check for updates automatically"
          description={
            updateStatus.automatic_available
              ? "Checks GitHub at startup and daily while open."
              : "This copy of Pipeline was not installed from an official release, so it checks for updates only when you ask."
          }
          checked={updateStatus.automatic}
          onChange={(value) => void saveAutomatic(value)}
        />
      )}
      {updateStatus?.error && (
        <Notice tone="error" role="alert">
          <p>
            Couldn’t read your update setting, so automatic checks are off. Use
            the switch above to set it again.
          </p>
          <ReportIssueLink />
        </Notice>
      )}
      <div className="settings-actions mt-4">
        <Button
          disabled={busy}
          onClick={async () => {
            setBusy(true);
            setError("");
            try {
              setUpdate(await updateClient.check());
            } catch (failure) {
              setError(
                typeof failure === "string" && failure
                  ? failure
                  : "Couldn’t check for updates. Check your connection, then retry.",
              );
            } finally {
              setBusy(false);
            }
          }}
        >
          {busy ? "Checking…" : "Check for updates"}
        </Button>
        {known?.update_available && (
          <>
            {known.can_install ? (
              <Button onClick={() => void installUpdate()}>
                Install version {known.latest}
              </Button>
            ) : (
              <Button
                onClick={() =>
                  openPage(known.download_url ?? known.release_url)
                }
              >
                Download version {known.latest}
              </Button>
            )}
            <Button onClick={() => openPage(known.release_url)}>
              Release notes
            </Button>
          </>
        )}
      </div>
      {(update || known?.update_available) && (
        <p role="status" className="settings-inline-status">
          {known?.update_available
            ? `Version ${known.latest} is available.`
            : "You’re up to date."}
        </p>
      )}
      {checkedAt && (
        <p className="settings-row-description">
          Last checked {dateTimeLabel(checkedAt)}.
        </p>
      )}
      <p className="settings-row-description mt-3">
        Pipeline by Michael Droste · MIT license ·{" "}
        <button
          type="button"
          className="underline hover:text-ink"
          onClick={() =>
            openPage(`${REPOSITORY}/blob/main/THIRD_PARTY_LICENSES.md`)
          }
        >
          Third-party licenses <span aria-hidden="true">↗</span>
        </button>{" "}
        ·{" "}
        <button
          type="button"
          className="underline hover:text-ink"
          onClick={() => openPage(REPOSITORY)}
        >
          Source code <span aria-hidden="true">↗</span>
        </button>
      </p>
      {error && (
        <Notice tone="error" role="alert">
          <p>{error}</p>
          <ReportIssueLink />
        </Notice>
      )}
    </SettingsCard>
  );
}
