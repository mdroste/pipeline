import type { ReactNode } from "react";
import ExternalLink from "../ui/ExternalLink";

export const ISSUES_URL = "https://github.com/mdroste/pipeline/issues";

/**
 * Opens the list where problems are reported. The address never carries the
 * error text, which can name private files.
 */
export function IssuesLink({
  className,
  children,
}: {
  className?: string;
  children: ReactNode;
}) {
  return (
    <ExternalLink url={ISSUES_URL} className={className}>
      {children}
    </ExternalLink>
  );
}

/**
 * The way to report a failure nobody expected: a crash, or an error toast. An
 * error that names its cause or its next step doesn't get one, since Help and
 * Settings both hold Report a problem.
 */
export default function ReportIssueLink() {
  return (
    <span className="mt-1 block text-ui-meta font-normal">
      <IssuesLink>Report this</IssuesLink>
    </span>
  );
}
