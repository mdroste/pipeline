import { limitSummary, type UsageEstimate } from "../lib/usageEstimate";
import type { RosterEntry } from "../lib/reviewModelTypes";
import Button from "../ui/Button";
import { Fact } from "../ui/Facts";
import Fold from "../ui/Fold";
import Notice from "../ui/Notice";
import {
  estimateCaveats,
  estimateHeadline,
  estimateWarnings,
  tokenLine,
} from "./review-setup/estimateSummary";

export const SUMMARY_NOTE = "mt-0.5 text-ui-meta leading-5 text-ink-muted";

/** The caveats behind an estimate, closed until asked for. */
export function EstimateCaveats({ notes }: { notes: string[] }) {
  return (
    <Fold variant="quiet" title="How this is estimated" className="mt-1">
      <ul className="list-disc space-y-0.5 pl-4 text-ui-meta leading-5 text-ink-muted">
        {notes.map((note) => (
          <li key={note}>{note}</li>
        ))}
      </ul>
    </Fold>
  );
}

/** Beside the limits a review starts under. The tutorial has no Settings to
 *  open, so it leaves out `onLimits`. */
export function ChangeLimits({
  disabled,
  onLimits,
}: {
  disabled?: boolean;
  onLimits?: () => void;
}) {
  if (!onLimits) return null;
  return (
    <Button
      size="sm"
      variant="link"
      className="ml-2"
      disabled={disabled}
      onClick={onLimits}
    >
      Change in Settings
    </Button>
  );
}

/** One review's estimate: a headline figure, one line of tokens, its warnings,
 *  the caveats behind "How this is estimated", and the limits. Rows of a
 *  `Facts` list. */
export default function RunUsageEstimate({
  estimate,
  roster,
  batchCount = 1,
  warn = true,
  disabled,
  onLimits,
}: {
  estimate?: UsageEstimate;
  roster?: RosterEntry[];
  batchCount?: number;
  /** False when "Check before starting." already gives the warnings. */
  warn?: boolean;
  disabled?: boolean;
  onLimits?: () => void;
}) {
  if (!estimate) return null;
  const limits = limitSummary(estimate);
  return (
    <>
      <Fact label="Estimated use">
        <p className="font-medium">
          {estimateHeadline(estimate, roster, { perDocument: batchCount > 1 })}
        </p>
        {estimate.callsHigh > 0 && (
          <p className={SUMMARY_NOTE}>{tokenLine(estimate)}</p>
        )}
        {warn &&
          estimateWarnings(estimate).map((warning) => (
            <Notice key={warning} tone="warning" role="status" className="my-2">
              {warning}
            </Notice>
          ))}
        {estimate.callsHigh > 0 && (
          <EstimateCaveats notes={estimateCaveats(estimate)} />
        )}
      </Fact>
      {(limits || onLimits) && (
        <Fact label="Limits">
          {limits ?? "None"}
          <ChangeLimits disabled={disabled} onLimits={onLimits} />
        </Fact>
      )}
    </>
  );
}
