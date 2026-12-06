import { Fragment } from "react";
import type { ReviewRoutingSummary } from "../../lib/reviewRuntimeTypes";

/** "Economics — Labor Macroeconomics" reads "Labor Macroeconomics" under an
 *  Economics review, and "Method — Formal Proofs" reads "Formal Proofs" in
 *  the Methods row. A subject from another discipline keeps its prefix. */
export function shortSpecialistLabel(label: string, domain: string): string {
  const separator = label.indexOf(" — ");
  if (separator === -1) return label;
  const prefix = label.slice(0, separator).trim().toLowerCase();
  if (prefix === "method" || prefix === "genre" || prefix === domain)
    return label.slice(separator + 3);
  return label;
}

/** What the orientation call decided this paper is, and which specialists it
 *  routed it to, as labelled rows of chips rather than one run-on sentence. */
export default function ReviewRoutingCard({
  routing,
  className = "",
}: {
  routing: ReviewRoutingSummary;
  className?: string;
}) {
  const domain = routing.primaryDomain?.trim() ?? "";
  const domainKey = domain.toLowerCase();
  // Older backends send only the combined specialist list.
  const groups = routing.subjectLabels
    ? [
        { label: "Subjects", items: routing.subjectLabels },
        { label: "Methods", items: routing.methodLabels ?? [] },
      ]
    : [{ label: "Specialists", items: routing.specialistLabels }];
  const shown = groups.filter((group) => group.items.length > 0);
  return (
    <section
      aria-label="About this paper"
      className={`rounded-ui-lg border border-line bg-surface px-5 py-4 ${className}`}
    >
      <div className="flex items-center justify-between gap-3">
        <h3 className="text-ui-meta font-semibold uppercase tracking-wide text-ink-muted">
          About this paper
        </h3>
        {domain && (
          <span className="rounded-full bg-accent-soft px-2 py-0.5 text-ui-meta font-medium text-accent">
            {domain}
          </span>
        )}
      </div>
      {routing.subject && (
        <p className="mt-1.5 text-sm leading-5 text-ink">{routing.subject}</p>
      )}
      {shown.length > 0 && (
        <dl className="mt-3 grid grid-cols-[auto_1fr] items-start gap-x-4 gap-y-2 border-t border-line pt-3">
          {shown.map((group) => (
            <Fragment key={group.label}>
              <dt className="text-xs leading-[1.625rem] text-ink-muted">
                {group.label}
              </dt>
              <dd>
                <ul className="flex flex-wrap gap-1.5">
                  {group.items.map((item, index) => (
                    <li
                      key={`${item}-${index}`}
                      title={item}
                      className="rounded-full border border-line bg-raised px-2.5 py-1 text-xs leading-4 text-ink"
                    >
                      {shortSpecialistLabel(item, domainKey)}
                    </li>
                  ))}
                </ul>
              </dd>
            </Fragment>
          ))}
        </dl>
      )}
    </section>
  );
}
