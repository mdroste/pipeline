import type { ReactNode } from "react";
import {
  formatTokens,
  formatUsd,
  limitSummary,
  type UsageEstimate,
} from "../lib/usageEstimate";

export const SUMMARY_NOTE =
  "mt-0.5 text-xs leading-5 text-gray-500 dark:text-gray-400";

/** One labelled line in the run preview's summary list. */
export function SummaryRow({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div className="grid gap-x-4 sm:grid-cols-[7rem_minmax(0,1fr)]">
      <dt className="text-ui-label text-ink-muted">{label}</dt>
      <dd className="min-w-0 text-ui-label text-ink">{children}</dd>
    </div>
  );
}

function range(low: number, high: number, format: (value: number) => string) {
  return low === high ? format(low) : `${format(low)}–${format(high)}`;
}

export default function RunUsageEstimate({
  estimate,
  batchCount = 1,
}: {
  estimate?: UsageEstimate;
  batchCount?: number;
}) {
  if (!estimate) return null;
  const limits = limitSummary(estimate);
  const hasApiCost =
    estimate.apiCostLow != null &&
    estimate.apiCostHigh != null &&
    (estimate.unpricedCalls === 0 || estimate.apiCostHigh > 0);
  const overLimit = estimate.exceedsCostLimit || estimate.exceedsCallLimit;
  return (
    <>
      <SummaryRow label="Estimated use">
        {range(estimate.callsLow, estimate.callsHigh, String)} model{" "}
        {estimate.callsHigh === 1 ? "call" : "calls"}
        {batchCount > 1 ? " per document" : ""}
        {hasApiCost &&
          ` · ${range(estimate.apiCostLow!, estimate.apiCostHigh!, formatUsd)} at API list price`}
        <p className={SUMMARY_NOTE}>
          {range(
            estimate.inputTokensLow,
            estimate.inputTokensHigh,
            formatTokens,
          )}{" "}
          tokens in ·{" "}
          {range(
            estimate.outputTokensLow,
            estimate.outputTokensHigh,
            formatTokens,
          )}{" "}
          out. Retries, tool reads, and the specialists chosen change actual
          use.
          {estimate.subscriptionCallsHigh > 0 &&
            " Subscription calls count against your plan's limits and are not billed per token."}
          {Boolean(estimate.localCallsHigh) &&
            ` Up to ${estimate.localCallsHigh} local calls use the configured local model.`}
          {estimate.unpricedCalls > 0 &&
            ` ${estimate.unpricedCalls} API call${estimate.unpricedCalls === 1 ? " has" : "s have"} no bounded price estimate, including native API calls whose internal usage cannot be predicted.`}
          {estimate.unpricedCalls > 0 &&
            estimate.maxCostUsd !== null &&
            " Your cost limit will stop unpriced API calls before they start. Choose a priced API connection or remove the cost limit to run them."}
        </p>
        {overLimit && (
          <p role="status" className="ui-notice ui-notice--warning mt-2">
            This estimate may exceed your limit. At the limit, Pipeline skips
            steps that have not started and saves completed results as a partial
            report.
          </p>
        )}
      </SummaryRow>
      {limits && <SummaryRow label="Limits">{limits}</SummaryRow>}
    </>
  );
}
