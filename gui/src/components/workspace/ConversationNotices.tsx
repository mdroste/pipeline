// The strip between the transcript and the message box: responses elsewhere
// the researcher should know about, then a neutral update, warnings, and the
// latest error. Every message here is one Notice; approvals live in the
// transcript beside the message that asked.
import { lazy, Suspense, useState, type ReactNode } from "react";
import {
  claudePlanRefused,
  saveClaudePlanAnswer,
} from "../../lib/claudePlanNotice";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import { Button } from "../../ui";
import Notice from "../../ui/Notice";

const ClaudePlanDialog = lazy(() => import("../ClaudePlanDialog"));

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
  // The message is back in the box, so confirming here lets it be sent again.
  const planRefused = claudePlanRefused(error);
  const [plan, setPlan] = useState<{
    pending: boolean;
    error: string | null;
  } | null>(null);
  const confirmPlan = async () => {
    setPlan({ pending: true, error: null });
    try {
      await saveClaudePlanAnswer(true);
      setPlan(null);
      onDismissError?.();
    } catch (failure) {
      setPlan({ pending: false, error: workbenchErrorMessage(failure) });
    }
  };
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
          action={
            planRefused && (
              <Button
                size="sm"
                onClick={() => setPlan({ pending: false, error: null })}
              >
                Review notice
              </Button>
            )
          }
        >
          {error}
        </Notice>
      )}
      {planRefused && plan && (
        <Suspense fallback={null}>
          <ClaudePlanDialog
            open
            pending={plan.pending}
            error={plan.error}
            onConfirm={() => void confirmPlan()}
            onClose={() => setPlan(null)}
          />
        </Suspense>
      )}
    </div>
  );
}
