/** The Details tab's Checks: what extraction recovered, how much of the text
 * planning read, how the steps finished, how quotes checked out, and what
 * still needs a person. Manual review shows even without a ledger. */
import type {
  ReportQuality,
  ValidationDisposition,
} from "../../lib/reviewTypes";
import { editLimitations } from "../../lib/reportPresentation";
import { Fact, Facts } from "../../ui/Facts";
import { DetailHeading } from "./DetailParts";
import { plural } from "../../lib/format";
import { QUOTE_CHECK_LABELS } from "./quoteStatus";

/** The check results as they read inside a line. */
const QUOTES = {
  found: QUOTE_CHECK_LABELS.found.toLowerCase(),
  partial: QUOTE_CHECK_LABELS.partial.toLowerCase(),
  not_found: QUOTE_CHECK_LABELS.not_found.toLowerCase(),
  not_checkable: QUOTE_CHECK_LABELS.not_checkable.toLowerCase(),
};

function Notes({ items }: { items: string[] }) {
  return (
    <ul className="space-y-1 text-warning">
      {items.map((item, index) => (
        <li className="break-words" key={`${index}-${item}`}>
          {item}
        </li>
      ))}
    </ul>
  );
}

export default function ReportChecks({
  quality,
  manualChecks = [],
  edits = false,
}: {
  /** The quality ledger, when the report has one. */
  quality?: ReportQuality;
  manualChecks?: ValidationDisposition[];
  /** The report is an edit list, whose passages are the document's own. */
  edits?: boolean;
}) {
  // Older ledgers may lack counts that newer ones always carry.
  const included = quality?.orientation_included_bytes ?? 0;
  const omitted = quality?.orientation_omitted_bytes ?? 0;
  const offered = included + omitted;
  // Never round a partial read up to 100%.
  const share = offered
    ? Math.min(99, Math.round((included / offered) * 100))
    : 0;
  const notes = quality?.limitations ?? [];
  const limitations = edits ? editLimitations(notes) : notes;
  return (
    <section aria-labelledby="report-checks-heading" className="min-w-0">
      <DetailHeading id="report-checks-heading">Checks</DetailHeading>
      <Facts>
        {quality && (
          <Fact label="Document">
            {[
              plural(quality.recovered_pages ?? 0, "page"),
              plural(quality.recovered_blocks ?? 0, "text block"),
              plural(
                quality.recovered_assets ?? 0,
                "figure or image",
                "figures and images",
              ),
            ].join(" · ")}
          </Fact>
        )}
        {offered > 0 && (
          <Fact label="Planning">
            {omitted ? `Read ${share}% of the text` : "Read the full text"}
          </Fact>
        )}
        {quality && (
          <>
            <Fact label="Steps">
              {quality.completed_steps?.length ?? 0} completed
              <span className="text-ink-muted">
                {" "}
                · {quality.failed_steps?.length ?? 0} failed ·{" "}
                {quality.skipped_steps?.length ?? 0} skipped
              </span>
            </Fact>
            {!edits && (
              <Fact label="Quotes">
                {quality.verified_evidence ?? 0} {QUOTES.found}
                <span className="text-ink-muted">
                  {" "}
                  · {quality.partially_verified_evidence ?? 0} {QUOTES.partial}{" "}
                  · {quality.unverified_evidence ?? 0} {QUOTES.not_found} ·{" "}
                  {quality.not_checkable_evidence ?? 0} {QUOTES.not_checkable}
                </span>
              </Fact>
            )}
          </>
        )}
        {manualChecks.length > 0 && (
          <Fact label="Manual review">
            <Notes items={manualChecks.map((decision) => decision.reason)} />
          </Fact>
        )}
        {quality && (
          <Fact label="Limitations">
            {limitations.length ? (
              <Notes items={limitations} />
            ) : (
              <span className="text-ink-muted">
                None reported by the automatic checks
              </span>
            )}
          </Fact>
        )}
      </Facts>
    </section>
  );
}
