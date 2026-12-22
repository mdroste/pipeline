import type { ReactNode } from "react";
import { claudeSignInEnding } from "../lib/claudeSignIn";
import type { DepsReport } from "../lib/settingsTypes";
import Notice from "../ui/Notice";

/** Shown only when the Claude Code sign-in is about to end. */
export default function ClaudeSignInWarning({
  dependencies,
  action,
  className,
}: {
  dependencies?: DepsReport | null;
  action?: ReactNode;
  className?: string;
}) {
  const ending = claudeSignInEnding(dependencies);
  if (!ending) return null;
  return (
    <Notice
      tone="warning"
      title={ending.title}
      action={action}
      className={className}
    >
      <p>
        Run <code>claude auth login</code> in Terminal to sign in again.
      </p>
    </Notice>
  );
}
