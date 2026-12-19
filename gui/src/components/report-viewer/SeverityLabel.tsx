// One severity label for the Findings list, the reader and its contents:
// sentence case, outlined, in the state color for that severity.
import { severityLabel } from "../../lib/reportPresentation";
import "./severity.css";

const TONES: Record<string, string> = {
  high: "report-severity--high",
  medium: "report-severity--medium",
  low: "report-severity--low",
};

export default function SeverityLabel({
  severity,
  className = "",
}: {
  severity: string;
  className?: string;
}) {
  const label = severityLabel(severity);
  if (!label) return null;
  return (
    <span
      className={`report-severity ${TONES[severity] ?? "report-severity--low"} ${className}`}
    >
      {label}
    </span>
  );
}
