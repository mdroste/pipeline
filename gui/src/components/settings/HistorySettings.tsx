import { reviewHistoryClient } from "../../lib/reviewHistoryClient";
import { useState, useEffect } from "react";
import { confirmDialog } from "../DialogService";

import type { Settings } from "../../lib/settingsTypes";
import type { RunsDiskUsage } from "../../lib/reviewTypes";

import ValidatedNumber from "./ValidatedNumber";
import ReportIssueLink from "../ReportIssueLink";
import Button from "../../ui/Button";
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
        `This will move ${preview.delete_count} completed report${
          preview.delete_count === 1 ? "" : "s"
        } (${fmtBytes(preview.delete_bytes)}). ` +
          `${preview.remaining_count} report${preview.remaining_count === 1 ? "" : "s"} ` +
          `(${fmtBytes(preview.remaining_bytes)}) will remain.\n\n` +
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
          : `Moved ${removed} completed report${removed === 1 ? "" : "s"} to Trash.`,
      );
      await loadUsage();
    } catch (error) {
      const detail = workbenchErrorMessage(error);
      setPurgeError(
        purgeStarted
          ? `Couldn’t move reports to Trash: ${detail}`
          : `Couldn’t preview cleanup. No reports were moved. ${detail}`,
      );
    } finally {
      setPurging(false);
    }
  };

  return (
    <div>
      <div className="mb-1.5 flex items-center gap-1.5">
        <span className="text-sm font-medium text-ink">
          Saved report limits
        </span>
        {usage && (
          <span className="ml-auto text-xs font-normal text-ink-muted">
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
        <span className="text-xs text-ink-muted">reports and</span>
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
        <span className="text-xs text-ink-muted">GB</span>
        <span className="text-xs text-ink-muted">0 = no limit</span>
        <Button
          onClick={purgeNow}
          disabled={
            purging ||
            (settings.max_saved_runs === 0 &&
              settings.max_saved_run_bytes === 0)
          }
        >
          {purging ? "Preparing cleanup…" : "Preview cleanup…"}
        </Button>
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
        <p role="status" className="settings-inline-status">
          {purgeResult}
        </p>
      )}
    </div>
  );
}

/* ── Shared UI Components ────────────────────────────────────────── */
