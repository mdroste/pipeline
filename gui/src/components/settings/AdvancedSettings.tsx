import { useEffect, useState } from "react";
import { getVersion } from "@tauri-apps/api/app";
import { updateClient } from "../../lib/updateClient";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-shell";
import type { Settings } from "../../lib/settingsTypes";
import type { UpdateInfo, UpdateStatus } from "../../lib/updateTypes";
import {
  projectClient,
  type ProjectCapabilities,
} from "../../lib/projectClient";
import { SectionHeader, SettingsCard, Toggle } from "./controls";
import { ReviewSaveFeedback } from "./SaveState";
import ReportIssueLink from "../ReportIssueLink";
import CommandLineSettings from "./CommandLineSettings";

export default function AdvancedSettings({
  settings,
  setSettings,
}: {
  settings: Settings;
  setSettings: (s: Settings) => void;
}) {
  const [diagnosticAttempt, setDiagnosticAttempt] = useState(0);
  const [versionError, setVersionError] = useState("");
  const [capabilitiesError, setCapabilitiesError] = useState("");
  const [diagnosticsLoading, setDiagnosticsLoading] = useState(true);
  const [version, setVersion] = useState("");
  const [update, setUpdate] = useState<UpdateInfo | null>(null);
  const [updateStatus, setUpdateStatus] = useState<UpdateStatus | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const [capabilities, setCapabilities] = useState<ProjectCapabilities | null>(
    null,
  );
  useEffect(() => {
    let live = true;
    setDiagnosticsLoading(true);
    setVersionError("");
    setCapabilitiesError("");
    void Promise.allSettled([
      getVersion().then(
        (value) => {
          if (live) setVersion(value);
        },
        (error) => {
          if (live) setVersionError(String(error));
        },
      ),
      projectClient.capabilities().then(
        (value) => {
          if (live) setCapabilities(value);
        },
        (error) => {
          if (live) setCapabilitiesError(String(error));
        },
      ),
    ]).finally(() => {
      if (live) setDiagnosticsLoading(false);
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
  }, [diagnosticAttempt]);
  // A fresh manual result takes precedence over the saved one.
  const known = update ?? updateStatus?.info ?? null;
  const checkedAt = known?.checked_at ?? updateStatus?.last_checked_at ?? null;
  const openPage = (url: string) =>
    void open(url).catch(() => setError("Could not open the release page."));
  // The banner at the top of the window shows progress and the restart.
  const installUpdate = async () => {
    setError("");
    try {
      await updateClient.startInstall();
    } catch (failure) {
      setError(
        typeof failure === "string" && failure
          ? failure
          : "Could not start the update. Try again.",
      );
    }
  };
  const saveAutomatic = async (enabled: boolean) => {
    setError("");
    try {
      setUpdateStatus(await updateClient.setAutomatic({ enabled }));
    } catch {
      setError("Could not save the update setting. Try again.");
    }
  };
  return (
    <>
      <SettingsCard id="advanced-logging">
        <SectionHeader title="Diagnostics" />
        <Toggle
          label="Verbose console logging"
          description="Include full commands and responses in console logs."
          checked={settings.verbose_logging}
          onChange={(value) =>
            setSettings({ ...settings, verbose_logging: value })
          }
        />
        <ReviewSaveFeedback />
      </SettingsCard>
      <SettingsCard id="workspace-diagnostics">
        <SectionHeader title="Installed tools" />
        {diagnosticsLoading ? (
          <p role="status" className="settings-row-description">
            Checking installed tools…
          </p>
        ) : capabilitiesError ? (
          <p role="alert" className="settings-error">
            Could not check installed tools. {capabilitiesError}{" "}
            <button
              className="ui-button ui-button--sm"
              onClick={() => setDiagnosticAttempt((value) => value + 1)}
            >
              Retry tools check
            </button>
          </p>
        ) : capabilities ? (
          <dl className="settings-capabilities">
            {[
              ["Platform", capabilities.platform],
              ["Git", capabilities.git ?? "Not found"],
              ["LaTeX", capabilities.latex ?? "Not found"],
              [
                "PDF tools",
                capabilities.pdfPages ?? "No system PDF renderer found",
              ],
              ["Stata", capabilities.stataPolicy],
            ].map(([key, value]) => (
              <div key={key}>
                <dt>{key}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        ) : (
          <p className="settings-row-description">
            Could not check installed tools.
          </p>
        )}
      </SettingsCard>
      <CommandLineSettings />
      <SettingsCard id="app-version">
        <SectionHeader
          title="Pipeline"
          description={
            diagnosticsLoading
              ? "Loading version…"
              : versionError
                ? "Could not read version"
                : `Version ${version}`
          }
        />
        {versionError && !diagnosticsLoading && (
          <p role="alert" className="settings-error">
            {versionError}{" "}
            <button
              className="ui-button ui-button--sm"
              onClick={() => setDiagnosticAttempt((value) => value + 1)}
            >
              Retry version check
            </button>
          </p>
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
          <p role="alert" className="settings-error">
            Could not read your update setting, so automatic checks are off. Use
            the switch above to set it again.
            <ReportIssueLink />
          </p>
        )}
        <div className="settings-actions mt-4">
          <button
            className="settings-button"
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
                    : "Could not check for updates. Check your connection and try again.",
                );
              } finally {
                setBusy(false);
              }
            }}
          >
            {busy ? "Checking…" : "Check for updates"}
          </button>
          {known?.update_available && (
            <>
              {known.can_install ? (
                <button
                  className="settings-button"
                  onClick={() => void installUpdate()}
                >
                  Install version {known.latest}
                </button>
              ) : (
                <button
                  className="settings-button"
                  onClick={() =>
                    openPage(known.download_url ?? known.release_url)
                  }
                >
                  Download version {known.latest}
                </button>
              )}
              <button
                className="settings-button"
                onClick={() => openPage(known.release_url)}
              >
                View release notes
              </button>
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
            Last checked{" "}
            {new Date(checkedAt).toLocaleString(undefined, {
              dateStyle: "medium",
              timeStyle: "short",
            })}
            .
          </p>
        )}
        {error && (
          <p role="alert" className="settings-error">
            {error}
            <ReportIssueLink />
          </p>
        )}
      </SettingsCard>
    </>
  );
}
