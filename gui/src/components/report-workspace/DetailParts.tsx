/** Small presentation pieces shared by the Details and Activity log tabs. */
import type { ReactNode } from "react";
import SectionHeading from "../../ui/SectionHeading";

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

/** A section heading for the Details tab. */
export function DetailHeading({
  id,
  children,
}: {
  id: string;
  children: ReactNode;
}) {
  return (
    <SectionHeading level={3} id={id} className="mb-1.5">
      {children}
    </SectionHeading>
  );
}
