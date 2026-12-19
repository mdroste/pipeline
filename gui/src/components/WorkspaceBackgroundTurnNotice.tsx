import Banner from "../ui/Banner";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import { BANNER_PRIORITY, useBannerTurn } from "./app/bannerSlot";

/**
 * A response still running, or waiting for approval, in a conversation the
 * researcher has left. Inside a conversation it is a notice above the message
 * box; elsewhere in the app (`banner`) it takes the shell's banner place.
 */
export default function WorkspaceBackgroundTurnNotice({
  title,
  waiting,
  onOpen,
  onOpenAutomations,
  banner = false,
}: {
  title: string | null;
  /** Approvals that response is waiting on. */
  waiting: number;
  onOpen: () => void;
  /** Set for an Automation's turn, which the Automations page stops. */
  onOpenAutomations?: () => void;
  /** Show as the app-wide banner rather than a notice in a conversation. */
  banner?: boolean;
}) {
  const conversation = title ? `“${title}”` : "another conversation";
  const automation = onOpenAutomations && waiting === 0;
  const message =
    waiting > 0
      ? `A response in ${conversation} is waiting for your approval.`
      : automation
        ? `Wait for the automation in ${conversation} before sending here.`
        : `Wait for the response in ${conversation} before sending here.`;
  const action = (
    <Button size="sm" onClick={automation ? onOpenAutomations : onOpen}>
      {automation ? "Open Automations" : "Open conversation"}
    </Button>
  );
  const shown = useBannerTurn(
    "approval-waiting",
    banner
      ? {
          priority: BANNER_PRIORITY.approvalWaiting,
          label: "A conversation needs your approval",
        }
      : null,
  );
  if (banner)
    return shown ? (
      <Banner tone="warning" actions={action}>
        {message}
      </Banner>
    ) : null;
  return (
    <Notice
      tone={waiting > 0 ? "warning" : "info"}
      role="status"
      action={action}
    >
      <p>{message}</p>
    </Notice>
  );
}
