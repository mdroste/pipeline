import type { ReviewRoutingSummary } from "../../lib/reviewRuntimeTypes";
import { Fact, Facts } from "../../ui/Facts";
import Tag from "../../ui/Tag";

/** "Economics — Labor Macroeconomics" reads "Labor Macroeconomics" under an
 *  Economics review, and "Method — Formal Proofs" reads "Formal Proofs" in
 *  the Methods row. A subject from another discipline keeps its prefix. */
function shortSpecialistLabel(label: string, domain: string): string {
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
        <h3 className="text-ui-body font-semibold text-ink">
          About this paper
        </h3>
        {domain && <Tag>{domain}</Tag>}
      </div>
      {routing.subject && (
        <p className="mt-1.5 text-ui-body leading-5 text-ink">
          {routing.subject}
        </p>
      )}
      {shown.length > 0 && (
        <Facts className="mt-3">
          {shown.map((group) => (
            <Fact key={group.label} label={group.label}>
              <ul className="flex flex-wrap gap-1.5">
                {group.items.map((item, index) => (
                  <li key={`${item}-${index}`}>
                    <Tag title={item}>
                      {shortSpecialistLabel(item, domainKey)}
                    </Tag>
                  </li>
                ))}
              </ul>
            </Fact>
          ))}
        </Facts>
      )}
    </section>
  );
}
