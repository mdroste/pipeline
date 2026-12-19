/** Small presentation pieces shared by the Details and Activity log tabs. */
import type { ReactNode } from "react";

/** One headline number with its label, as in the summary rows. */
export function Stat({
  value,
  label,
  title,
}: {
  value: ReactNode;
  label: string;
  title?: string;
}) {
  return (
    <div title={title}>
      <div className="text-ui-title font-semibold leading-6 tabular-nums text-ink">
        {value}
      </div>
      <div className="text-ui-meta text-ink-muted">{label}</div>
    </div>
  );
}

/** A label and its value on one ruled line of a definition list. */
export function FactRow({
  label,
  children,
}: {
  label: string;
  children: ReactNode;
}) {
  return (
    <div className="grid grid-cols-[7.5rem_minmax(0,1fr)] gap-3 border-t border-line py-2 text-ui-label">
      <dt className="text-ink-muted">{label}</dt>
      <dd className="min-w-0 text-ink">{children}</dd>
    </div>
  );
}

/** A section heading for the Details tab. */
export function DetailHeading({
  id,
  children,
}: {
  id: string;
  children: ReactNode;
}) {
  return (
    <h3 id={id} className="mb-1.5 text-ui-body font-semibold text-ink">
      {children}
    </h3>
  );
}
