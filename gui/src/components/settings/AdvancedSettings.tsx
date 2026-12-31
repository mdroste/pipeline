import { useEffect, useState } from "react";
import type { Settings } from "../../lib/settingsTypes";
import {
  projectClient,
  type ProjectCapabilities,
} from "../../lib/projectClient";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import Notice from "../../ui/Notice";
import Skeleton from "../../ui/Skeleton";
import { SectionHeader, SettingsCard, Toggle } from "./controls";
import { ReviewSaveFeedback } from "./SaveState";
import CommandLineSettings from "./CommandLineSettings";
import { workbenchErrorMessage } from "../../lib/workbenchError";

/** The operating system as researchers name it, not its internal ID. */
const PLATFORM_NAMES: Record<string, string> = {
  macos: "macOS",
  windows: "Windows",
  linux: "Linux",
};

/** Settings → Advanced: the tools found on this computer, logging, and the
 * command-line tools. The version and updates are under About Pipeline
 * (AppVersionSettings). The facts are short; the long Stata policy the engine
 * reports is summarized in one line here. */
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
      <SettingsCard id="workspace-diagnostics">
        <SectionHeader title="This computer" />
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
          <Facts>
            <Fact label="Platform">
              {PLATFORM_NAMES[capabilities.platform] ?? capabilities.platform}
            </Fact>
            <Fact label="Git">{capabilities.git ?? "Not found"}</Fact>
            <Fact label="LaTeX">{capabilities.latex ?? "Not found"}</Fact>
            <Fact label="PDF tools">
              {capabilities.pdfPages ?? "No system PDF renderer found"}
            </Fact>
            <Fact label="Stata">Runs in batch mode.</Fact>
          </Facts>
        ) : (
          <p className="settings-row-description">
            Couldn’t check installed tools.
          </p>
        )}
        <div className="border-t border-line">
          <Toggle
            label="Verbose console logging"
            description="Include full commands and responses in console logs."
            checked={settings.verbose_logging}
            onChange={(value) =>
              setSettings({ ...settings, verbose_logging: value })
            }
          />
        </div>
        <ReviewSaveFeedback />
      </SettingsCard>
      <CommandLineSettings />
    </>
  );
}
