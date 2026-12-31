/** Rough preflight range computed by the host for one Review. */
export interface UsageEstimate {
  documentTokens: number;
  callsLow: number;
  callsHigh: number;
  /** Requests a call limit counts, at most. Direct API and local connections
   *  send one for each round trip. */
  requestsHigh?: number;
  inputTokensLow: number;
  inputTokensHigh: number;
  /** Input that repeats earlier requests of an agent turn. */
  cachedInputTokensLow: number;
  cachedInputTokensHigh: number;
  outputTokensLow: number;
  outputTokensHigh: number;
  apiCostLow?: number | null;
  apiCostHigh?: number | null;
  unpricedCalls: number;
  subscriptionCallsHigh: number;
  localCallsHigh?: number;
  /** Seconds on a local model, once Pipeline has timed it. */
  localSecondsLow?: number | null;
  localSecondsHigh?: number | null;
  maxCostUsd?: number | null;
  maxCalls?: number | null;
  maxMinutes?: number | null;
  exceedsCostLimit: boolean;
  exceedsCallLimit: boolean;
}

/** Tokens in an estimate, to whole thousands: 45_678 → "46k", since a tenth
 * would claim more than an estimate knows. An automation's limits and the
 * dashboard's Usage round the same way. What a call or a review used keeps its
 * tenth on purpose, with `fmtTokens` in consolePresentation.ts; keep the two
 * apart. */
export function formatTokens(value: number): string {
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (value >= 1_000) return `${Math.round(value / 1_000)}k`;
  return String(value);
}

/** Dollars and cents, with a tenth of a cent only for amounts under ten
 * cents, where whole cents would hide the difference. */
export function formatUsd(value: number): string {
  return `$${value.toFixed(value > 0 && value < 0.0995 ? 3 : 2)}`;
}

/** "20–50 minutes" or "2–5 hours", rounded to what an estimate can support. */
export function formatDuration(low: number, high: number): string {
  if (high < 90) return "a minute or two";
  const hours = high >= 2 * 3600;
  const unit = hours ? 3600 : 60;
  const round = (seconds: number) => {
    const value = seconds / unit;
    if (hours || value < 10) return Math.max(1, Math.round(value));
    return Math.round(value / 5) * 5;
  };
  const [from, to] = [round(low), round(high)];
  const name = hours ? "hours" : "minutes";
  return from === to ? `${to} ${name}` : `${from}–${to} ${name}`;
}

export function limitSummary(estimate: UsageEstimate): string | null {
  const parts: string[] = [];
  if (estimate.maxCostUsd) parts.push(`${formatUsd(estimate.maxCostUsd)}`);
  if (estimate.maxCalls) parts.push(`${estimate.maxCalls} model calls`);
  if (estimate.maxMinutes) parts.push(`${estimate.maxMinutes} minutes`);
  return parts.length > 0 ? parts.join(" · ") : null;
}
