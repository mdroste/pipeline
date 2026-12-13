import type { Settings } from "../../lib/settingsTypes";

/**
 * Settings the dependency check never reads: tuning, limits and retention.
 * Saving one of these does not need a new check, which starts several CLI
 * processes. Any other field, including ones added later, counts as one that
 * may change readiness.
 */
const NOT_READINESS = new Set<string>([
  "max_workers",
  "max_concurrent_reviews",
  "max_retries",
  "step_timeout_secs",
  "verbose_logging",
  "pdf_extraction_timeout_secs",
  "reuse_pdf_extraction_cache",
  "review_max_cost_usd",
  "review_max_calls",
  "review_max_minutes",
  "review_max_reads",
  "review_validation_max_reads",
  "max_saved_runs",
  "max_saved_run_bytes",
]);

const readsReadiness = (field: string) =>
  !NOT_READINESS.has(field) &&
  // PaddleOCR tuning; whether to use the GPU decides what is required.
  (!field.startsWith("paddle_") || field === "paddle_use_gpu");

/** A key that changes only when a save may change what the dependency check finds. */
export function readinessKey(settings: Settings): string {
  return JSON.stringify(
    Object.entries(settings)
      .filter(([field]) => readsReadiness(field))
      .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)),
  );
}
