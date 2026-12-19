import { providerFamilies } from "../../lib/connections";
import { fmtTokens } from "../../lib/consolePresentation";
import type { RunSummary } from "../../lib/reviewTypes";

export function fmtBytes(n: number): string {
  if (n >= 1_000_000_000) return (n / 1_000_000_000).toFixed(1) + " GB";
  if (n >= 1_000_000) return (n / 1_000_000).toFixed(1) + " MB";
  if (n >= 1_000) return (n / 1_000).toFixed(0) + " KB";
  return n + " B";
}

export function hasReportedUsage(run: RunSummary): boolean {
  return run.input_tokens + run.output_tokens > 0;
}

/** Whether a run reported tokens or model calls. */
export function hasUsage(run: RunSummary): boolean {
  return hasReportedUsage(run) || (run.model_round_trips ?? 0) > 0;
}

/** The Usage column: "50k in · 2k out", or the model calls alone. */
export function usageSummary(run: RunSummary): string {
  if (hasReportedUsage(run))
    return `${fmtTokens(run.input_tokens)} in · ${fmtTokens(run.output_tokens)} out`;
  const calls = run.model_round_trips ?? 0;
  return calls > 0 ? `${calls} model ${calls === 1 ? "call" : "calls"}` : "—";
}

export function fmtDuration(secs: number): string {
  if (secs <= 0) return "—";
  const m = Math.floor(secs / 60);
  const s = secs % 60;
  return m > 0 ? `${m}m ${s}s` : `${s}s`;
}

const MODEL_FAMILIES = new Map<string, string>(
  providerFamilies.map(({ id, label }) => [id, label]),
);

/** The model service a run used, by its family name ("ChatGPT", "Claude"). */
export function modelServiceLabel(provider: string): string {
  return MODEL_FAMILIES.get(provider) ?? provider;
}

/** A review's name in lists: its title, else its document's name. */
export const runName = (run: { title: string; input_name: string }) =>
  run.title || run.input_name;

export const isRunning = (run: RunSummary) => run.status === "running";
export const RUNNING_TITLE =
  "This review is still running. Its report opens here when it finishes.";
