import {
  chatgptAccountClient,
  PLAN_USE_OFF,
} from "../lib/chatgptAccountClient";
import {
  allowAutomations,
  openChatgptUsage,
  welcomeToPlan,
} from "../lib/chatgptNotes";
import { useEffect, useRef, useState } from "react";
import type { WorkspaceModelCatalog } from "../lib/workbench/runtimeTypes";
import ReportIssueLink from "./ReportIssueLink";
import { Badge, Button, IconButton, Notice } from "../ui";
import { Menu, MenuItem } from "../ui/Menu";
import { Icon } from "../ui/icons";
import useChatgptAccount, {
  type ChatgptAccount,
} from "./settings/useChatgptAccount";

/**
 * The ChatGPT account panel. Settings passes the reader it shares with the
 * OpenAI card's status pill; on its own the panel reads the account itself.
 * A status line (state and email), one main action, and a More menu for the
 * rest. Usage lives in ChatGPT, which tells connected apps nothing about it.
 */
export default function ChatgptConnection({
  account: shared,
  onAccountChange,
  onStatusChange,
}: {
  account?: ChatgptAccount;
  onAccountChange?: () => void;
  onStatusChange?: () => void;
}) {
  const own = useChatgptAccount({
    onAccountChange,
    onStatusChange,
    enabled: !shared,
  });
  const { status, busy, error, identity, act, isCurrent } = shared ?? own;
  const signedIn = status?.account.status === "chatgpt";
  const planOff = status?.account.unsupportedAccountType === PLAN_USE_OFF;
  const [catalog, setCatalog] = useState<WorkspaceModelCatalog | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const moreAnchor = useRef<HTMLButtonElement>(null);
  // Models belong to one account.
  useEffect(() => setCatalog(null), [identity]);
  useEffect(() => void welcomeToPlan(status), [status]);
  const disabled = busy || !status || status.loginInProgress;
  const login = (another = false) =>
    void act(() => chatgptAccountClient.loginStart(another));
  const loadModels = () =>
    void act(async () => {
      const account = identity;
      const models = await chatgptAccountClient.models();
      // Models for an account that has since changed don't apply.
      if (isCurrent(account)) setCatalog(models);
    });
  return (
    <div role="group" aria-label="ChatGPT account" className="space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1.5">
        <p className="flex min-w-0 flex-wrap items-center gap-x-1.5 text-sm">
          {signedIn ? (
            <>
              <Badge kind="ok" label="Signed in" showLabel />
              {status.account.email && (
                <span className="truncate">· {status.account.email}</span>
              )}
            </>
          ) : planOff ? (
            "Pipeline can't use your ChatGPT plan yet."
          ) : status?.signInAgain ? (
            "Pipeline connects to ChatGPT in a new way. Sign in again to keep using it."
          ) : status ? (
            "Not signed in to ChatGPT."
          ) : (
            "Checking ChatGPT account…"
          )}
        </p>
        <div className="flex flex-wrap items-center gap-1.5">
          {signedIn ? (
            <>
              <Button disabled={disabled} onClick={loadModels}>
                Models
              </Button>
              <Button onClick={openChatgptUsage}>Manage usage</Button>
            </>
          ) : (
            <Button
              variant="primary"
              disabled={disabled}
              onClick={() => login()}
            >
              {planOff ? "Turn on plan use" : "Continue with ChatGPT"}
            </Button>
          )}
          {status?.pendingLogin && (
            <Button
              disabled={busy}
              onClick={() =>
                void act(() =>
                  chatgptAccountClient.loginCancel({ ...status.pendingLogin }),
                )
              }
            >
              Cancel sign-in
            </Button>
          )}
          <IconButton
            ref={moreAnchor}
            label="More account actions"
            aria-haspopup="menu"
            aria-expanded={moreOpen}
            onClick={() => setMoreOpen((open) => !open)}
          >
            <Icon name="more" />
          </IconButton>
          <Menu
            open={moreOpen}
            onClose={() => setMoreOpen(false)}
            anchorRef={moreAnchor}
            label="More account actions"
          >
            {status?.existingAccounts?.map((account) => (
              <MenuItem
                key={account.source}
                disabled={disabled}
                onSelect={() =>
                  void act(() =>
                    chatgptAccountClient.selectExisting({
                      source: account.source,
                    }),
                  )
                }
              >
                Use {account.label}
              </MenuItem>
            ))}
            <MenuItem disabled={disabled} onSelect={() => login(true)}>
              Use another account
            </MenuItem>
            {signedIn && !status.seen?.includes("automations") && (
              <MenuItem
                disabled={disabled}
                onSelect={() => void act(allowAutomations)}
              >
                Allow automations
              </MenuItem>
            )}
            <MenuItem disabled={busy} onSelect={() => void act(async () => {})}>
              Refresh
            </MenuItem>
            {(signedIn || planOff) && (
              <MenuItem
                danger
                disabled={disabled}
                onSelect={() => void act(() => chatgptAccountClient.logout())}
              >
                Sign out
              </MenuItem>
            )}
          </Menu>
        </div>
      </div>
      {status?.loginInProgress && (
        <p className="text-sm">Finish signing in to ChatGPT in your browser.</p>
      )}
      {catalog && (
        <details className="settings-disclosure">
          <summary>
            Available models <span>{catalog.models.length} models</span>
          </summary>
          <div className="space-y-2">
            {catalog.models.map((model) => (
              <p className="text-sm" key={model.id}>
                {model.displayName}
                {model.isDefault ? " · Default" : ""}
                <span className="ml-2 text-xs text-ink-muted">
                  {model.supportedReasoningEfforts
                    .map((effort) => effort.reasoningEffort)
                    .join(" · ")}
                </span>
              </p>
            ))}
          </div>
        </details>
      )}
      {error && (
        <Notice tone="error" role="alert">
          {error}
          <ReportIssueLink />
        </Notice>
      )}
    </div>
  );
}
