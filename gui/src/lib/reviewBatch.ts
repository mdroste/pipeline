/**
 * The batch last started from New review. A batch is a set of ordinary queued
 * reviews, one per document; this remembers which queue entries belong
 * together so the Batch page can show their progress and results as a group.
 * Kept in local storage beside the queue it points into, which also survives
 * a window reload. Entries the queue has since dropped are simply not shown.
 */
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "./optionalPreference";

const KEY = "pipeline.review.latestBatch";

export interface ReviewBatch {
  /** Queue keys of the batch's reviews, in document order. */
  keys: string[];
  /** When the batch was queued, epoch milliseconds. */
  startedAt: number;
}

export function rememberBatch(batch: ReviewBatch) {
  writeOptionalPreference(KEY, JSON.stringify(batch));
}

export function latestBatch(): ReviewBatch | null {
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
