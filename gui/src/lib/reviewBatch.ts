/**
 * The batch last started from New review. A batch is a set of ordinary queued
 * reviews, one per document. The queue owns membership. Hosts without
 * batch identifiers rely on the exact keys returned by the launch instead.
 */
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "./optionalPreference";
import type { QueuedRun } from "./reviewTypes";

const KEY = "pipeline.review.latestBatch";

export interface ReviewBatch {
  /** Queue keys of the batch's reviews, in document order. */
  keys: string[];
  /** When the batch was queued, epoch milliseconds. */
  startedAt: number;
}

let accepted: ReviewBatch | undefined;
export function rememberBatch(batch: ReviewBatch) {
  accepted = batch;
  // A quota failure must not resurrect the previous batch on reload.
  writeOptionalPreference(KEY, null);
  writeOptionalPreference(KEY, JSON.stringify(batch));
}

export function latestBatch(): ReviewBatch | null {
  if (accepted) return accepted;
  const saved = readOptionalPreference(KEY);
  if (!saved) return null;
  try {
    const value = JSON.parse(saved) as Partial<ReviewBatch>;
    if (
      !Array.isArray(value.keys) ||
      !value.keys.every((key) => typeof key === "string") ||
      typeof value.startedAt !== "number"
    )
      return null;
    return { keys: value.keys, startedAt: value.startedAt };
  } catch {
    return null;
  }
}

/** A link to a dismissed batch must never select another batch instead. */
export function batchRows(runs: QueuedRun[], requested?: string) {
  let batchId = requested;
  for (let i = runs.length - 1; i >= 0 && !batchId; i--)
    batchId = runs[i].batchId ?? undefined;
  if (batchId) {
    const rows = runs.filter((row) => row.batchId === batchId);
    return { batchId, rows, startedAt: rows[0]?.queuedAt };
  }
  const legacy = latestBatch();
  const byKey = new Map(runs.map((row) => [row.key, row]));
  return {
    batchId: null,
    rows: legacy?.keys.flatMap((key) => byKey.get(key) ?? []) ?? [],
    startedAt: legacy?.startedAt,
  };
}
