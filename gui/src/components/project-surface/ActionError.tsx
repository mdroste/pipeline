import { useEffect, useRef } from "react";
import Notice from "../../ui/Notice";
import ReportIssueLink from "../ReportIssueLink";

/**
 * The failure of a project tool's last action, from research-studio's
 * useStudioAction, as an error Notice: "Couldn't …" as its lead, then the reason
 * and the report-issue link. These tools scroll, and the button that failed
 * can be far below, so the notice scrolls into view when it appears.
 */
export default function ActionError({
  lead,
  error,
}: {
  /** What failed, such as "Couldn't save the snapshot." */
  lead: string;
  error: string | null;
}) {
  const notice = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (error) notice.current?.scrollIntoView?.({ block: "nearest" });
  }, [error]);
  if (!error) return null;
  return (
    <Notice ref={notice} tone="error" role="alert" title={lead}>
      {error}
      <ReportIssueLink />
    </Notice>
  );
}
