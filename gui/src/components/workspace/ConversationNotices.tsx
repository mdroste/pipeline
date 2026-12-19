// The strip between the transcript and the message box: responses elsewhere
// the researcher should know about, then a neutral update, warnings, and the
// latest error. Every message here is one Notice; approvals live in the
// transcript beside the message that asked.
import type { ReactNode } from "react";
import Notice from "../../ui/Notice";
import ReportIssueLink from "../ReportIssueLink";

export default function ConversationNotices({
  background,
  notice,
  warnings,
  error,
  onDismissError,
}: {
  /** Responses in other conversations, already rendered as notices. */
  background?: ReactNode;
  notice: string | null;
  warnings: string[];
  error: string | null;
  onDismissError?: () => void;
}) {
  return (
    <div className="workspace-conversation-notices">
      {background}
      {notice && (
        <Notice role="status" tone="info">
          {notice}
        </Notice>
      )}
      {warnings.map((warning) => (
        <Notice key={warning} role="status" tone="warning">
          {warning}
        </Notice>
      ))}
      {error && (
        <Notice
          role="alert"
          tone="error"
          onDismiss={onDismissError}
          dismissLabel="Dismiss error"
        >
          {error}
          <ReportIssueLink />
        </Notice>
      )}
    </div>
  );
}
