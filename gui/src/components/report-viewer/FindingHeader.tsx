// The one header for a finding, wherever it appears: the reader, a report
// without a finding index or in its raw form, and the Findings detail. Its
// meta line names the finding's position, severity and topic, and its title
// is a level-three heading. The class names are the reader's, which the
// report's copy menu also recognizes.
import type { HTMLAttributes, ReactNode } from "react";
import SeverityLabel from "./SeverityLabel";
import "./findingHeader.css";

export default function FindingHeader({
  position,
  severity,
  topic,
  title,
  actions,
  className = "",
  ...props
}: Omit<HTMLAttributes<HTMLDivElement>, "title"> & {
  /** "Finding 3 of 14", or "Finding 3" when the total is unknown. */
  position: string;
  severity?: string;
  topic?: ReactNode;
  /** Left out when an edit has none; its card is named another way. */
  title?: ReactNode;
  /** Controls at the end of the meta line. */
  actions?: ReactNode;
}) {
  return (
    <div {...props} className={`reader-finding ${className}`}>
      <div className="reader-meta">
        <span className="reader-position">{position}</span>
        {severity && <SeverityLabel severity={severity} />}
        {topic && <span className="reader-topic">{topic}</span>}
        {actions && <div className="reader-actions">{actions}</div>}
      </div>
      {title && (
        <div className="reader-title" role="heading" aria-level={3}>
          {title}
        </div>
      )}
    </div>
  );
}
