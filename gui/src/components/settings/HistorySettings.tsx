import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import { useState, useEffect } from "react";
import { confirmDialog } from "../DialogService";

import type { Settings } from "../../lib/settingsTypes";
import type { RunsDiskUsage } from "../../lib/reviewTypes";

import ValidatedNumber from "./ValidatedNumber";
import ReportIssueLink from "../ReportIssueLink";
import { workbenchErrorMessage } from "../../lib/workbenchError";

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

  const fmtBytes = (n: number) =>
    n >= 1_000_000_000
      ? (n / 1_000_000_000).toFixed(1) + " GB"
      : n >= 1_000_000
        ? (n / 1_000_000).toFixed(0) + " MB"
        : (n / 1_000).toFixed(0) + " KB";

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
        "Move reports to Trash?\n\n" +
          `This will move ${preview.delete_count} completed report${
            preview.delete_count === 1 ? "" : "s"
          } (${fmtBytes(preview.delete_bytes)}). ` +
          `${preview.remaining_count} report${preview.remaining_count === 1 ? "" : "s"} ` +
          `(${fmtBytes(preview.remaining_bytes)}) will remain.\n\n` +
          "You can restore reports from Trash for 30 days. After that, Pipeline deletes them permanently.",
        {
          title: "Move old reports to Trash",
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
          : `Moved ${removed} completed report${removed === 1 ? "" : "s"} to Trash.`,
      );
      await loadUsage();
    } catch (error) {
      const detail = workbenchErrorMessage(error);
      setPurgeError(
        purgeStarted
          ? `Could not move reports to Trash: ${detail}`
          : `Could not preview cleanup. No reports were moved. ${detail}`,
      );
    } finally {
      setPurging(false);
    }
  };

  return (
    <div>
      <div className="mb-1.5 flex items-center gap-1.5">
        <span className="text-sm font-medium text-gray-700 dark:text-neutral-300">
          Saved report limits
        </span>
        {usage && (
          <span className="ml-auto text-xs font-normal text-gray-500 dark:text-neutral-400">
            {usage.count} report{usage.count === 1 ? "" : "s"} ·{" "}
            {fmtBytes(usage.bytes)}
            {usage.trash_count > 0 &&
              ` · ${fmtBytes(usage.trash_bytes)} in Trash`}
          </span>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <ValidatedNumber
          label="Maximum saved reports"
          value={settings.max_saved_runs}
          max={1000000}
          onChange={(value) =>
            setSettings({ ...settings, max_saved_runs: value })
          }
        />
        <span className="text-xs text-gray-500">reports and</span>
        <ValidatedNumber
          label="Review history size limit in GB"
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
        <span className="text-xs text-gray-500">GB</span>
        <span className="text-xs text-gray-500">0 = no limit</span>
        <button
          onClick={purgeNow}
          disabled={
            purging ||
            (settings.max_saved_runs === 0 &&
              settings.max_saved_run_bytes === 0)
          }
          className="px-3 py-2 text-sm rounded-lg border border-gray-300 dark:border-neutral-600 text-gray-700 dark:text-neutral-300 hover:bg-gray-50 dark:hover:bg-neutral-800 disabled:opacity-40 disabled:cursor-not-allowed transition-colors"
          title={
            settings.max_saved_runs === 0 && settings.max_saved_run_bytes === 0
              ? "Set a limit above 0 to preview cleanup"
              : "Preview reports beyond these limits"
          }
        >
          {purging ? "Preparing cleanup…" : "Preview cleanup…"}
        </button>
      </div>
      <p className="settings-row-description mt-3">
        After each review, Pipeline keeps the newest reports and moves older
        completed ones to Trash to meet these limits. Reports that are pinned,
        annotated, in a project, or not completed are never moved, so they can
        keep history above the limit. Reports in Trash use disk space until
        permanent deletion, 30 days after they were moved.
      </p>
      {purgeError && (
        <p role="alert" className="mt-2 text-sm text-danger">
          {purgeError}
          <ReportIssueLink />
        </p>
      )}
      {purgeResult && (
        <p role="status" className="mt-2 text-sm text-success">
          {purgeResult}
        </p>
      )}
    </div>
  );
}

/* ── Shared UI Components ────────────────────────────────────────── */
