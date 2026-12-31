import type { BatchDocument } from "../../lib/batchReview";
import { limitSummary } from "../../lib/usageEstimate";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import PreparedModelTable from "../PreparedModelTable";
import { SUMMARY_NOTE } from "../RunUsageEstimate";
import {
  inputKindLabel,
  overLimit,
  providerNames,
  unpricedStopped,
} from "./estimateSummary";
import { sameRosters } from "./reviewSteps";

function documentWarnings({ plan }: BatchDocument): string[] {
  const estimate = plan.usageEstimate;
  const warnings = [...(plan.inputNotices ?? [])];
  if (estimate && overLimit(estimate))
    warnings.push(
      "This review may exceed its limit and produce a partial report.",
    );
  if (estimate && unpricedStopped(estimate))
    warnings.push(
      "The cost limit will stop unpriced API calls before they start.",
    );
  if (plan.backupUnavailable)
    warnings.push(
      `Your backup, ${providerNames([plan.backupUnavailable])}, isn’t connected. If you reach a usage limit, this review stops.`,
    );
  return warnings;
}

/** The documents of a batch, closed unless one of them needs a look. Their
 *  models are listed here only when they differ. */
export default function BatchDocuments({
  documents,
}: {
  documents: BatchDocument[];
}) {
  const shared = sameRosters(documents.map(({ plan }) => plan.modelRoster));
  const limits = new Set(
    documents.flatMap(({ plan }) =>
      plan.usageEstimate ? [limitSummary(plan.usageEstimate)] : [],
    ),
  );
  const rows = documents.map((document) => ({
    ...document,
    warnings: documentWarnings(document),
  }));
  return (
    <Fold
      title={`Selected documents (${documents.length})`}
      open={rows.some(
        ({ plan, warnings }) =>
          warnings.length > 0 || plan.readiness?.ready === false,
      )}
    >
      <ul className="divide-y divide-line">
        {rows.map(({ path, plan, warnings }) => (
          <li key={path} className="py-2.5">
            <p className="text-ui-label font-medium break-all">{path}</p>
            <p className={SUMMARY_NOTE}>
              {inputKindLabel(plan.inputInterpretation || plan.inputMode)} ·{" "}
              {plan.readiness?.ready === false ? "Needs attention" : "Ready"} ·{" "}
              {(plan.providers && providerNames(plan.providers)) ||
                "No providers listed"}
            </p>
            {!plan.usageEstimate ? (
              <p className={SUMMARY_NOTE}>Usage unavailable.</p>
            ) : (
              limits.size > 1 && (
                <p className={SUMMARY_NOTE}>
                  {limitSummary(plan.usageEstimate)}
                </p>
              )
            )}
            {warnings.length > 0 && (
              <Notice
                tone="warning"
                role="status"
                aria-label={`Warnings for ${path}`}
                className="mt-2 break-all"
              >
                <span className="sr-only">{path}</span>
                <ul>
                  {warnings.map((warning, index) => (
                    <li key={index}>{warning}</li>
                  ))}
                </ul>
              </Notice>
            )}
            {!shared && <PreparedModelTable entries={plan.modelRoster} />}
          </li>
        ))}
      </ul>
    </Fold>
  );
}
