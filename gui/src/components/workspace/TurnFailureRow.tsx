// Why a response did not finish, saved with its turn so it stays in the
// transcript, and the way forward: Retry for the newest one, a shortcut for a
// known cause, and Copy details. Retry sends the prompt again only when
// clicked; nothing here retries on its own.
import Button from "../../ui/Button";
import { Icon } from "../../ui/icons";
import { openChatgptUsage } from "../../lib/chatgptNotes";
import { copyText } from "../../lib/clipboard";
import { router } from "../../lib/router";
import type { TurnFailure } from "../../lib/workspaceTurnLabels";
import type { MessageMenuTarget } from "../MessageMenuItems";
import type { ContextMenuController } from "../../ui";
import ReportIssueLink from "../ReportIssueLink";
import { MODEL_CHIP_ATTRIBUTE } from "./composerChoices";

function openModelChoice() {
  document
    .querySelector<HTMLButtonElement>(`[${MODEL_CHIP_ATTRIBUTE}]`)
    ?.click();
}

export default function TurnFailureRow({
  failure,
  onRetry,
  onMenu,
}: {
  failure: TurnFailure;
  /** Sends the failed prompt again. Set only for the newest failure. */
  onRetry?: () => void;
  onMenu?: ContextMenuController<MessageMenuTarget>["onContextMenu"];
}) {
  const { text, cause } = failure;
  return (
    <div
      role="group"
      aria-label="Response failed"
      className="workspace-turn-failure"
      onContextMenu={onMenu?.({ kind: "failure", text })}
    >
      <Icon name="warning" className="workspace-turn-failure-icon h-4 w-4" />
      <div className="min-w-0 flex-1">
        <p>{text}</p>
        <div className="workspace-turn-failure-actions">
          {onRetry && (
            <Button size="sm" onClick={onRetry}>
              Retry
            </Button>
          )}
          {cause === "signedOut" && (
            <Button
              size="sm"
              onClick={() =>
                void router.navigate({ page: "settings", section: "providers" })
              }
            >
              Open model settings
            </Button>
          )}
          {cause === "usageLimit" && text.includes("ChatGPT") && (
            <Button size="sm" onClick={openChatgptUsage}>
              Manage usage
            </Button>
          )}
          {cause === "usageLimit" && (
            <Button size="sm" onClick={openModelChoice}>
              Change model
            </Button>
          )}
          <Button
            size="sm"
            variant="quiet"
            onClick={() => void copyText(text, "error details")}
          >
            Copy details
          </Button>
        </div>
        {cause === "unknown" && <ReportIssueLink />}
      </div>
    </div>
  );
}
