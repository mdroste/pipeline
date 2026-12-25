import { useState } from "react";
import { open as openUrl } from "@tauri-apps/plugin-shell";
import { CLAUDE_PLAN_RULES_URL } from "../lib/claudePlanNotice";
import { Button, Dialog } from "../ui";

/**
 * A text link to Anthropic's page on running Claude Code in other products. It
 * takes the size and color of the text around it.
 */
export function ClaudePlanRulesLink({
  className = "",
}: {
  className?: string;
}) {
  const [failed, setFailed] = useState(false);
  return failed ? (
    <span className={className}>
      {CLAUDE_PLAN_RULES_URL.replace("https://", "")}
    </span>
  ) : (
    <a
      href={CLAUDE_PLAN_RULES_URL}
      onClick={(event) => {
        event.preventDefault();
        void openUrl(CLAUDE_PLAN_RULES_URL).catch(() => setFailed(true));
      }}
      className={`cursor-pointer underline underline-offset-2 hover:text-ink ${className}`}
    >
      Anthropic’s rules
    </a>
  );
}

/**
 * The Claude plan notice by itself: for someone who already uses Pipeline, and
 * from the Claude row of the Get started guide. It records nothing; the caller
 * saves the answer. Closing it any other way than "I understand" leaves the
 * Claude plan unused.
 */
export default function ClaudePlanDialog({
  open,
  pending = false,
  error = null,
  onConfirm,
  onClose,
}: {
  open: boolean;
  pending?: boolean;
  error?: string | null;
  onConfirm: () => void;
  onClose: () => void;
}) {
  return (
    <Dialog
      open={open}
      onClose={onClose}
      size="sm"
      title="Before Pipeline uses your Claude plan"
      dismissible={!pending}
      bodyClassName="space-y-3"
      footer={
        <>
          <ClaudePlanRulesLink className="mr-auto text-ui-label text-ink-muted" />
          <Button data-autofocus disabled={pending} onClick={onClose}>
            Not now
          </Button>
          <Button variant="primary" disabled={pending} onClick={onConfirm}>
            I understand
          </Button>
        </>
      }
    >
      <p>
        Pipeline runs your own Claude Code with your sign-in. Anthropic’s rules
        for Claude Code appear to allow this, but Anthropic hasn’t confirmed it
        for Pipeline.
      </p>
      <p>
        Anthropic can change its terms or restrict an account at any time. None
        of this applies to an Anthropic API key.
      </p>
      {error && (
        <p role="alert" className="text-ui-label text-danger">
          Couldn’t save your answer: {error}
        </p>
      )}
    </Dialog>
  );
}
