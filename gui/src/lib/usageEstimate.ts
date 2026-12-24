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
  maxCostUsd?: number | null;
  maxCalls?: number | null;
  maxMinutes?: number | null;
  exceedsCostLimit: boolean;
  exceedsCallLimit: boolean;
}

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

export function limitSummary(estimate: UsageEstimate): string | null {
  const parts: string[] = [];
  if (estimate.maxCostUsd) parts.push(`${formatUsd(estimate.maxCostUsd)}`);
  if (estimate.maxCalls) parts.push(`${estimate.maxCalls} model calls`);
  if (estimate.maxMinutes) parts.push(`${estimate.maxMinutes} minutes`);
  return parts.length > 0 ? parts.join(" · ") : null;
}
