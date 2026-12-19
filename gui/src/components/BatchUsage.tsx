import { type BatchDocument } from "../lib/batchReview";
import {
  formatTokens,
  formatUsd,
  limitSummary,
  type UsageEstimate,
} from "../lib/usageEstimate";
import PreparedModelTable from "./PreparedModelTable";
import Notice from "../ui/Notice";
import { EstimateCaveats, SummaryRow, SUMMARY_NOTE } from "./RunUsageEstimate";
import {
  estimateCaveats,
  hasApiCost,
  inputKindLabel,
  overLimit,
  providerNames,
  range,
  subscriptionPlans,
  unpricedStopped,
} from "./review-setup/estimateSummary";

type Bounds = [low: number, high: number];

function perDocument(values: Bounds[]): string | null {
  if (values.length === 0) return null;
  return range(
    Math.min(...values.map(([low]) => low)),
    Math.max(...values.map(([, high]) => high)),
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
 *  a small per-document and total table, and "How this is estimated". */
export default function BatchUsage({
  documents,
}: {
  documents: BatchDocument[];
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
      `About ${total(calls)} model calls across ${estimates.length} ${
        estimates.length === 1 ? "document" : "documents"
      }`,
    priced.length > 0 && `${total(cost, formatUsd)} at API list price`,
    subscription &&
      `${priced.length ? "some calls count" : "counts"} toward ${subscriptionPlans(roster)}`,
  ]
    .filter(Boolean)
    .join(" · ");
  const perDocumentCost = cost.length
    ? range(
        Math.min(...cost.map(([low]) => low)),
        Math.max(...cost.map(([, high]) => high)),
        formatUsd,
      )
    : null;
  const perDocumentTokens = tokens.length
    ? range(
        Math.min(...tokens.map(([low]) => low)),
        Math.max(...tokens.map(([, high]) => high)),
        formatTokens,
      )
    : null;
  return (
    <SummaryRow label="Estimated use">
      {headline && <p className="font-medium">{headline}</p>}
      {estimates.length > 0 && (
        <table className="mt-2 w-full max-w-md text-left text-xs">
          <thead className="text-ink-muted">
            <tr>
              <td />
              <th scope="col" className="py-1 pr-3 font-medium">
                Per document
              </th>
              <th scope="col" className="py-1 font-medium">
                Total
              </th>
            </tr>
          </thead>
          <tbody className="tabular-nums">
            <tr className="border-t border-line">
              <th scope="row" className="py-1 pr-3 font-normal text-ink-muted">
                Model calls
              </th>
              <td className="py-1 pr-3">{perDocument(calls)}</td>
              <td className="py-1">{total(calls)}</td>
            </tr>
            {perDocumentCost && (
              <tr className="border-t border-line">
                <th
                  scope="row"
                  className="py-1 pr-3 font-normal text-ink-muted"
                >
                  API list price
                </th>
                <td className="py-1 pr-3">{perDocumentCost}</td>
                <td className="py-1">{total(cost, formatUsd)}</td>
              </tr>
            )}
            {perDocumentTokens && (
              <tr className="border-t border-line">
                <th
                  scope="row"
                  className="py-1 pr-3 font-normal text-ink-muted"
                >
                  Tokens in
                </th>
                <td className="py-1 pr-3">{perDocumentTokens}</td>
                <td className="py-1">{total(tokens, formatTokens)}</td>
              </tr>
            )}
          </tbody>
        </table>
      )}
      {estimates.length < documents.length && (
        <p className={SUMMARY_NOTE}>
          Usage unavailable for {documents.length - estimates.length} of{" "}
          {documents.length} documents.
        </p>
      )}
      {limits.length === 1 && limits[0] && (
        <p className={SUMMARY_NOTE}>Limits for each review: {limits[0]}.</p>
      )}
      {notes.length > 0 && <EstimateCaveats notes={notes} />}
      <details className="mt-3" open>
        <summary className="cursor-pointer">
          Selected documents ({documents.length})
        </summary>
        {documents.map(({ path, plan }) => {
          const estimate: UsageEstimate | undefined = plan.usageEstimate;
          const notices = [...(plan.inputNotices ?? [])];
          if (estimate && overLimit(estimate))
            notices.push(
              "This review may exceed its limit and produce a partial report.",
            );
          if (estimate && unpricedStopped(estimate))
            notices.push(
              "The cost limit will stop unpriced API calls before they start.",
            );
          if (plan.backupUnavailable)
            notices.push(
              `Your backup, ${providerNames([plan.backupUnavailable])}, isn't connected. If you reach a usage limit, this review stops.`,
            );
          return (
            <section
              key={path}
              className="border-t border-line py-3 break-words"
            >
              <p className="font-medium break-all">{path}</p>
              <p className={SUMMARY_NOTE}>
                {inputKindLabel(plan.inputInterpretation || plan.inputMode)} ·{" "}
                {plan.readiness?.ready === false ? "Needs attention" : "Ready"}{" "}
                ·{" "}
                {(plan.providers && providerNames(plan.providers)) ||
                  "No providers listed"}
              </p>
              {!estimate ? (
                <p className={SUMMARY_NOTE}>Usage unavailable.</p>
              ) : (
                limits.length > 1 && (
                  <p className={SUMMARY_NOTE}>{limitSummary(estimate)}</p>
                )
              )}
              {notices.length > 0 && (
                <Notice
                  tone="warning"
                  role="status"
                  aria-label={`Warnings for ${path}`}
                  className="mt-2 break-all"
                >
                  <span className="sr-only">{path}</span>
                  <ul>
                    {notices.map((notice, index) => (
                      <li key={index}>{notice}</li>
                    ))}
                  </ul>
                </Notice>
              )}
              <PreparedModelTable entries={plan.modelRoster} />
            </section>
          );
        })}
      </details>
    </SummaryRow>
  );
}
