import type { ReactNode } from "react";
import "./FindingFilter.css";

/** A selected value can be a long report title. Keep the field name visible. */
export default function FindingFilter({
  label,
  value,
  onChange,
  children,
}: {
  label: string;
  value: string;
  onChange: (value: string) => void;
  children: ReactNode;
}) {
  return (
    <label className="flex min-w-0 flex-col gap-1 text-ui-meta text-ink-muted">
      {label}
      <select
        aria-label={`Finding ${label.toLowerCase()} filter`}
        value={value}
        onChange={(event) => onChange(event.target.value)}
      >
        {children}
      </select>
    </label>
  );
}
