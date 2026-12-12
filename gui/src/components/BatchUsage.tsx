import { PROVIDER_LABELS, type Provider } from "../lib/providers";
import { type BatchDocument } from "../lib/batchReview";
import { formatUsd, limitSummary } from "../lib/usageEstimate";
import PreparedModelTable from "./PreparedModelTable";
import { SummaryRow, SUMMARY_NOTE } from "./RunUsageEstimate";

export default function BatchUsage({
  documents,
}: {
  documents: BatchDocument[];
}) {
  const estimates = documents.flatMap(({ plan }) =>
    plan.usageEstimate ? [plan.usageEstimate] : [],
  );
  const priced = estimates.filter(
    (e) =>
      e.apiCostLow != null &&
      e.apiCostHigh != null &&
      (e.unpricedCalls === 0 || e.apiCostHigh > 0),
  );
  const low = estimates.reduce((sum, e) => sum + e.callsLow, 0);
  const high = estimates.reduce((sum, e) => sum + e.callsHigh, 0);
  const unpriced = estimates.reduce((sum, e) => sum + e.unpricedCalls, 0);
  const subscription = estimates.reduce(
    (sum, e) => sum + e.subscriptionCallsHigh,
    0,
  );
  const local = estimates.reduce((sum, e) => sum + (e.localCallsHigh ?? 0), 0);
  const limits = [...new Set(estimates.map((e) => limitSummary(e)))];
  return (
    <>
      <SummaryRow label="Batch estimate">
        {estimates.length > 0 && (
          <p>
            {low === high ? low : `${low}–${high}`} model calls across{" "}
            {estimates.length} estimated{" "}
            {estimates.length === 1 ? "document" : "documents"}
          </p>
        )}
        {priced.length > 0 && (
          <p>
            {formatUsd(priced.reduce((sum, e) => sum + e.apiCostLow!, 0))}–
            {formatUsd(priced.reduce((sum, e) => sum + e.apiCostHigh!, 0))} at
            API list price for priced calls
          </p>
        )}
        {subscription > 0 && (
          <p>
            Up to {subscription} subscription calls count toward your plan’s
            limits.
          </p>
        )}
        {local > 0 && <p>Up to {local} calls use your local model.</p>}
        {unpriced > 0 && (
          <p>
            {unpriced} API {unpriced === 1 ? "call has" : "calls have"} no
            bounded price estimate.
          </p>
        )}
        {estimates.length < documents.length && (
          <p>
            Usage unavailable for {documents.length - estimates.length} of{" "}
            {documents.length} documents.
          </p>
        )}
        {limits.length === 1 && limits[0] && (
          <p>Limits per review · {limits[0]}</p>
        )}
        <details className="mt-3" open>
          <summary className="cursor-pointer">
            Selected documents ({documents.length})
          </summary>
          {documents.map(({ path, plan }) => {
            const notices = [...(plan.inputNotices ?? [])];
            if (
              plan.usageEstimate?.exceedsCallLimit ||
              plan.usageEstimate?.exceedsCostLimit
            )
              notices.push(
                "This review may exceed its limit and produce a partial report.",
              );
            if (
              plan.usageEstimate?.unpricedCalls &&
              plan.usageEstimate.maxCostUsd != null
            )
              notices.push(
                "The cost limit will stop unpriced API calls before they start.",
              );
            if (plan.backupUnavailable)
              notices.push(`Backup unavailable: ${plan.backupUnavailable}`);
            return (
              <section
                key={path}
                className="border-t border-line py-3 break-words"
              >
                <p className="font-medium break-all">{path}</p>
                <p className={SUMMARY_NOTE}>
                  {plan.inputInterpretation || plan.inputMode} ·{" "}
                  {plan.readiness?.ready === false
                    ? "Needs attention"
                    : "Ready"}{" "}
                  ·{" "}
                  {plan.providers
                    ?.map((id) => PROVIDER_LABELS[id as Provider] ?? id)
                    .join(", ") || "No providers listed"}
                </p>
                {!plan.usageEstimate ? (
                  <p>Usage unavailable</p>
                ) : (
                  limits.length > 1 && <p>{limitSummary(plan.usageEstimate)}</p>
                )}
                {notices.length > 0 && (
                  <div
                    key={path}
                    role="status"
                    aria-label={`Warnings for ${path}`}
                    className="ui-notice ui-notice--warning break-all"
                  >
                    <span className="sr-only">{path}</span>
                    <ul>
                      {notices.map((notice, index) => (
                        <li key={index}>{notice}</li>
                      ))}
                    </ul>
                  </div>
                )}
                <PreparedModelTable entries={plan.modelRoster} />
              </section>
            );
          })}
        </details>
      </SummaryRow>
    </>
  );
}
