import { useEffect, useState } from "react";
import type { Settings } from "../../lib/settingsTypes";
import {
  projectClient,
  type ProjectCapabilities,
} from "../../lib/projectClient";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import Skeleton from "../../ui/Skeleton";
import { openGetStarted } from "../../lib/getStarted";
import { SectionHeader, SettingsCard, Toggle } from "./controls";
import { ReviewSaveFeedback, SettingRow } from "./SaveState";
import CommandLineSettings from "./CommandLineSettings";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** The operating system as researchers name it, not its internal ID. */
const PLATFORM_NAMES: Record<string, string> = {
  macos: "macOS",
  windows: "Windows",
  linux: "Linux",
};

/** Settings → Advanced: logging, research tools found, command-line tools.
 * The version and updates are under About Pipeline (AppVersionSettings).
 * Installed tools shows short facts; the long Stata policy the engine reports
 * is summarized in one line here. */
export default function AdvancedSettings({
  settings,
  setSettings,
}: {
  settings: Settings;
  setSettings: (s: Settings) => void;
}) {
  const [diagnosticAttempt, setDiagnosticAttempt] = useState(0);
  const [capabilitiesError, setCapabilitiesError] = useState("");
  const [diagnosticsLoading, setDiagnosticsLoading] = useState(true);
  const [capabilities, setCapabilities] = useState<ProjectCapabilities | null>(
    null,
  );
  useEffect(() => {
    let live = true;
    setDiagnosticsLoading(true);
    setCapabilitiesError("");
    projectClient
      .capabilities()
      .then(
        (value) => {
          if (live) setCapabilities(value);
        },
        (error) => {
          if (live) setCapabilitiesError(workbenchErrorMessage(error));
        },
      )
      .finally(() => {
        if (live) setDiagnosticsLoading(false);
      });
    return () => {
      live = false;
    };
  }, [diagnosticAttempt]);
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
        <SettingRow id="welcome-card" label="Welcome card">
          <Button onClick={() => openGetStarted("welcome")}>Show again</Button>
        </SettingRow>
      </SettingsCard>
      <SettingsCard id="workspace-diagnostics">
        <SectionHeader title="Installed tools" />
        {diagnosticsLoading ? (
          <Skeleton label="Checking installed tools…" lines={4} />
        ) : capabilitiesError ? (
          <Notice
            tone="error"
            role="alert"
            action={
              <Button
                size="sm"
                onClick={() => setDiagnosticAttempt((value) => value + 1)}
              >
                Retry
              </Button>
            }
          >
            <p>Couldn’t check installed tools. {capabilitiesError}</p>
          </Notice>
        ) : capabilities ? (
          <dl className="settings-capabilities">
            {[
              [
                "Platform",
                PLATFORM_NAMES[capabilities.platform] ?? capabilities.platform,
              ],
              ["Git", capabilities.git ?? "Not found"],
              ["LaTeX", capabilities.latex ?? "Not found"],
              [
                "PDF tools",
                capabilities.pdfPages ?? "No system PDF renderer found",
              ],
              [
                "Stata",
                "Runs in batch mode. Test your command profile before relying on it.",
              ],
            ].map(([key, value]) => (
              <div key={key}>
                <dt>{key}</dt>
                <dd>{value}</dd>
              </div>
            ))}
          </dl>
        ) : (
          <p className="settings-row-description">
            Couldn’t check installed tools.
          </p>
        )}
      </SettingsCard>
      <CommandLineSettings />
    </>
  );
}
