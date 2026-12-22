/** The Details tab's Checks: what extraction recovered, how much of the text
 * planning read, how the steps finished, how quotations checked out, and
 * what still needs a person. Manual review shows even without a ledger. */
import type {
  ReportQuality,
  ValidationDisposition,
} from "../../lib/reviewTypes";
import { editLimitations } from "../../lib/reportPresentation";
import { DetailHeading, FactRow } from "./DetailParts";

const counted = (count: number | undefined, one: string, many = `${one}s`) =>
  `${(count ?? 0).toLocaleString()} ${count === 1 ? one : many}`;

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
      <dl>
        {quality && (
          <FactRow label="Document">
            {[
              counted(quality.recovered_pages, "page"),
              counted(quality.recovered_blocks, "text block"),
              counted(
                quality.recovered_assets,
                "figure or image",
                "figures and images",
              ),
            ].join(" · ")}
          </FactRow>
        )}
        {offered > 0 && (
          <FactRow label="Planning">
            {omitted ? `Read ${share}% of the text` : "Read the full text"}
            <span className="text-ink-muted">
              {" "}
              · {included.toLocaleString()} of {offered.toLocaleString()} bytes
            </span>
          </FactRow>
        )}
        {quality && (
          <>
            <FactRow label="Steps">
              {quality.completed_steps?.length ?? 0} completed
              <span className="text-ink-muted">
                {" "}
                · {quality.failed_steps?.length ?? 0} failed ·{" "}
                {quality.skipped_steps?.length ?? 0} skipped
              </span>
            </FactRow>
            {!edits && (
              <FactRow label="Quotations">
                {quality.verified_evidence ?? 0} verified
                <span className="text-ink-muted">
                  {" "}
                  · {quality.partially_verified_evidence ?? 0} partial ·{" "}
                  {quality.unverified_evidence ?? 0} unverified ·{" "}
                  {quality.not_checkable_evidence ?? 0} not checkable
                </span>
              </FactRow>
            )}
          </>
        )}
        {manualChecks.length > 0 && (
          <FactRow label="Manual review">
            <Notes items={manualChecks.map((decision) => decision.reason)} />
          </FactRow>
        )}
        {quality && (
          <FactRow label="Limitations">
            {limitations.length ? (
              <Notes items={limitations} />
            ) : (
              <span className="text-ink-muted">
                None reported by the automatic checks
              </span>
            )}
          </FactRow>
        )}
      </dl>
    </section>
  );
}
