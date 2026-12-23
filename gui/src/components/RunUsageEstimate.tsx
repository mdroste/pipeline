import type { ReactNode } from "react";
import { limitSummary, type UsageEstimate } from "../lib/usageEstimate";
import type { RosterEntry } from "../lib/reviewModelTypes";
import Notice from "../ui/Notice";
import {
  estimateCaveats,
  estimateHeadline,
  overLimit,
  tokenLine,
  unpricedStopped,
} from "./review-setup/estimateSummary";

export const SUMMARY_NOTE = "mt-0.5 text-xs leading-5 text-ink-muted";

/** One labelled line in the review details' summary list. */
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

/** The caveats behind an estimate, closed until asked for. */
export function EstimateCaveats({ notes }: { notes: string[] }) {
  return (
    <details className="mt-1 text-xs leading-5 text-ink-muted">
      <summary className="cursor-pointer">How this is estimated</summary>
      <ul className="mt-1 list-disc space-y-0.5 pl-4">
        {notes.map((note) => (
          <li key={note}>{note}</li>
        ))}
      </ul>
    </details>
  );
}

/** Warnings that must stay visible next to an estimate. */
export function EstimateWarnings({ estimate }: { estimate: UsageEstimate }) {
  return (
    <>
      {unpricedStopped(estimate) && (
        <Notice tone="warning" className="mt-2">
          Your cost limit will stop unpriced API calls before they start. Choose
          a priced API connection or remove the cost limit to run them.
        </Notice>
      )}
      {overLimit(estimate) && (
        <Notice tone="warning" role="status" className="mt-2">
          This estimate may exceed your limit. At the limit, Pipeline skips
          steps that have not started and saves completed results as a partial
          report.
        </Notice>
      )}
    </>
  );
}

/** One review's estimate: a headline figure, one line of tokens, and the
 *  caveats behind "How this is estimated". */
export default function RunUsageEstimate({
  estimate,
  roster,
  batchCount = 1,
}: {
  estimate?: UsageEstimate;
  roster?: RosterEntry[];
  batchCount?: number;
}) {
  if (!estimate) return null;
  const limits = limitSummary(estimate);
  return (
    <>
      <SummaryRow label="Estimated use">
        <p className="font-medium">
          {estimateHeadline(estimate, roster, { perDocument: batchCount > 1 })}
        </p>
        {estimate.callsHigh > 0 && (
          <>
            <p className={SUMMARY_NOTE}>{tokenLine(estimate)}</p>
            <EstimateCaveats notes={estimateCaveats(estimate)} />
          </>
        )}
        <EstimateWarnings estimate={estimate} />
      </SummaryRow>
      {limits && <SummaryRow label="Limits">{limits}</SummaryRow>}
    </>
  );
}
