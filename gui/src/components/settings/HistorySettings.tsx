import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import { useState, useEffect } from "react";
import { confirmDialog } from "../DialogService";

import type { Settings } from "../../lib/settingsTypes";
import type { RunsDiskUsage } from "../../lib/reviewTypes";

import ValidatedNumber from "./ValidatedNumber";
import { SectionHeader } from "./controls";
import Button from "../../ui/Button";
import Notice from "../../ui/Notice";
import SettingRow from "../../ui/SettingRow";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { formatBytes, plural } from "../../lib/format";

/** Settings → Reviews → Review history: how much of it is kept. */
export function RunRetention({
  settings,
  setSettings,
}: {
  settings: Settings;
  setSettings: (s: Settings) => void;
}) {
  const [usage, setUsage] = useState<RunsDiskUsage | null>(null);
  const [purging, setPurging] = useState(false);
  const [purgeError, setPurgeError] = useState<string | null>(null);
  const [purgeResult, setPurgeResult] = useState<string | null>(null);

  const loadUsage = async () => {
    try {
      setUsage(await reviewHistoryClient.usage());
    } catch {
      setUsage(null);
    }
  };
  useEffect(() => {
    void loadUsage();
  }, []);

  const purgeNow = async () => {
    setPurging(true);
    setPurgeError(null);
    setPurgeResult(null);
    let purgeStarted = false;
    try {
      const preview = await reviewHistoryClient.previewPurge({
        keep: settings.max_saved_runs,
        maxBytes: settings.max_saved_run_bytes,
      });
      if (preview.delete_count === 0) {
        setPurgeResult("No reports are over these limits.");
        await loadUsage();
        return;
      }
      const confirmed = await confirmDialog(
        `This will move ${plural(preview.delete_count, "completed report")} ` +
          `(${formatBytes(preview.delete_bytes)}). ` +
          `${plural(preview.remaining_count, "report")} ` +
          `(${formatBytes(preview.remaining_bytes)}) will remain.\n\n` +
          "You can restore reports from Trash for 30 days. After that, Pipeline deletes them permanently.",
        {
          title: "Move old reports to Trash?",
          confirmLabel: "Move to Trash",
          destructive: true,
        },
      );
      if (!confirmed) return;

      purgeStarted = true;
      const removed = await reviewHistoryClient.purge({
        keep: settings.max_saved_runs,
        maxBytes: settings.max_saved_run_bytes,
        previewToken: preview.preview_token,
      });
      setPurgeResult(
        removed === 0
          ? "No reports are over these limits."
          : `Moved ${plural(removed, "completed report")} to Trash.`,
      );
      await loadUsage();
    } catch (error) {
      const detail = workbenchErrorMessage(error);
      setPurgeError(
        purgeStarted
          ? `Couldn’t move reports to Trash. ${detail}`
          : `Couldn’t preview cleanup. No reports were moved. ${detail}`,
      );
    } finally {
      setPurging(false);
    }
  };

  return (
    <>
      <SectionHeader
        title="Review history"
        action={
          usage && (
            <span className="ui-muted">
              {plural(usage.count, "report")} · {formatBytes(usage.bytes)}
              {usage.trash_count > 0 &&
                ` · ${formatBytes(usage.trash_bytes)} in Trash`}
            </span>
          )
        }
      />
      {/* The rows keep the names that Settings search and older links use. */}
      <SettingRow id="Maximum saved reports" label="Reports to keep">
        <ValidatedNumber
          label="Reports to keep"
          value={settings.max_saved_runs}
          max={1000000}
          onChange={(value) =>
            setSettings({ ...settings, max_saved_runs: value })
          }
        />
      </SettingRow>
      <SettingRow id="Review history size limit in GB" label="Size limit (GB)">
        <ValidatedNumber
          label="Size limit (GB)"
          value={
            (settings.max_saved_run_bytes ?? 5_000_000_000) / 1_000_000_000
          }
          max={1000}
          step={0.1}
          onChange={(value) =>
            setSettings({
              ...settings,
              max_saved_run_bytes: Math.round(value * 1_000_000_000),
            })
          }
        />
      </SettingRow>
      <p className="settings-row-description mt-2">0 = no limit</p>
      <Button
        className="mt-3"
        onClick={purgeNow}
        disabled={
          purging ||
          (settings.max_saved_runs === 0 && settings.max_saved_run_bytes === 0)
        }
      >
        {purging ? "Preparing cleanup…" : "Preview cleanup…"}
      </Button>
      <p className="settings-row-description mt-3">
        Older completed reports move to Trash, where they stay for 30 days.
        Pinned, annotated and project reports are never moved.
      </p>
      {purgeError && (
        <Notice variant="inline" tone="error" role="alert" className="mt-2">
          {purgeError}
        </Notice>
      )}
      {purgeResult && (
        <p role="status" className="ui-muted mt-2">
          {purgeResult}
        </p>
      )}
    </>
  );
}
