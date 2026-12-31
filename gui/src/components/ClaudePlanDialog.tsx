import { CLAUDE_PLAN_RULES_URL } from "../lib/claudePlanNotice";
import { Button, Dialog, ExternalLink, Notice } from "../ui";

/**
 * A text link to Anthropic's page on running Claude Code in other products. It
 * takes the size and color of the text around it.
 */
export function ClaudePlanRulesLink() {
  return (
    <ExternalLink url={CLAUDE_PLAN_RULES_URL}>Anthropic’s rules</ExternalLink>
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
          <span className="mr-auto text-ui-label text-ink-muted">
            <ClaudePlanRulesLink />
          </span>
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
        <Notice variant="inline" tone="error" role="alert">
          Couldn’t save your answer. {error}
        </Notice>
      )}
    </Dialog>
  );
}
