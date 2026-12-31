import type { BatchDocument } from "../lib/batchReview";
import { plural } from "../lib/format";
import { formatTokens, formatUsd, limitSummary } from "../lib/usageEstimate";
import { Fact } from "../ui/Facts";
import {
  ChangeLimits,
  EstimateCaveats,
  SUMMARY_NOTE,
} from "./RunUsageEstimate";
import {
  estimateCaveats,
  hasApiCost,
  range,
  subscriptionPlans,
} from "./review-setup/estimateSummary";

type Bounds = [low: number, high: number];

function perDocument(
  values: Bounds[],
  format: (value: number) => string = String,
) {
  return range(
    Math.min(...values.map(([low]) => low)),
    Math.max(...values.map(([, high]) => high)),
    format,
  );
}

function total(values: Bounds[], format: (value: number) => string = String) {
  return range(
    values.reduce((sum, [low]) => sum + low, 0),
    values.reduce((sum, [, high]) => sum + high, 0),
    format,
  );
}

/** A batch's estimate in the same three tiers as one review's: a headline,
 *  a small per-document and total table, and "How this is estimated". One row
 *  of a `Facts` list. */
export default function BatchUsage({
  documents,
  disabled,
  onLimits,
}: {
  documents: BatchDocument[];
  disabled?: boolean;
  onLimits?: () => void;
}) {
  const estimates = documents.flatMap(({ plan }) =>
    plan.usageEstimate ? [plan.usageEstimate] : [],
  );
  const priced = estimates.filter(hasApiCost);
  const calls: Bounds[] = estimates.map((e) => [e.callsLow, e.callsHigh]);
  const cost: Bounds[] = priced.map((e) => [e.apiCostLow!, e.apiCostHigh!]);
  const tokens: Bounds[] = estimates.map((e) => [
    e.inputTokensLow,
    e.inputTokensHigh,
  ]);
  const subscription = estimates.some((e) => e.subscriptionCallsHigh > 0);
  const limits = [...new Set(estimates.map((e) => limitSummary(e)))];
  const roster = documents.flatMap(({ plan }) => plan.modelRoster ?? []);
  const notes = [
    ...new Set(estimates.flatMap((estimate) => estimateCaveats(estimate))),
  ];
  const headline = [
    estimates.length > 0 &&
      `About ${total(calls)} model calls across ${plural(estimates.length, "document")}`,
    priced.length > 0 && `${total(cost, formatUsd)} at API list price`,
    subscription &&
      `${priced.length ? "some calls count" : "counts"} toward ${subscriptionPlans(roster)}`,
  ]
    .filter(Boolean)
    .join(" · ");
  const rows = [
    { label: "Model calls", values: calls },
    { label: "API list price", values: cost, format: formatUsd },
    { label: "Tokens in", values: tokens, format: formatTokens },
  ].filter(({ values }) => values.length > 0);
  return (
    <Fact label="Estimated use">
      {headline && <p className="font-medium">{headline}</p>}
      {rows.length > 0 && (
        <table className="ui-table mt-2 max-w-md">
          <thead>
            <tr>
              <td />
              <th scope="col" className="num">
                Per document
              </th>
              <th scope="col" className="num">
                Total
              </th>
            </tr>
          </thead>
          <tbody>
            {rows.map(({ label, values, format }) => (
              <tr key={label}>
                <th scope="row">{label}</th>
                <td className="num">{perDocument(values, format)}</td>
                <td className="num">{total(values, format)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      {estimates.length < documents.length && (
        <p className={SUMMARY_NOTE}>
          Usage unavailable for {documents.length - estimates.length} of{" "}
          {documents.length} documents.
        </p>
      )}
      {limits.length === 1 && (limits[0] || onLimits) && (
        <p className={SUMMARY_NOTE}>
          Limits for each review: {limits[0] ?? "none"}.
          <ChangeLimits disabled={disabled} onLimits={onLimits} />
        </p>
      )}
      {notes.length > 0 && <EstimateCaveats notes={notes} />}
    </Fact>
  );
}
