import { chatgptAccountClient } from "../lib/chatgptAccountClient";
import { Fragment, useEffect, useRef, useState } from "react";
import type {
  RateLimitWindow,
  WorkspaceModelCatalog,
  WorkspaceRateLimits,
} from "../lib/workbench/runtimeTypes";
import ReportIssueLink from "./ReportIssueLink";
import { Badge, Button, IconButton, Notice } from "../ui";
import { Menu, MenuItem } from "../ui/Menu";
import { Icon } from "../ui/icons";
import useChatgptAccount, {
  type ChatgptAccount,
} from "./settings/useChatgptAccount";

/** Names a rate-limit window by its length, such as "7-day limit". A window
 *  with no reported length is named by its place: the short-term window, or
 *  the longer-term one behind it. */
function windowLimitLabel(minutes: number | null, longer: boolean) {
  if (!minutes) return longer ? "Longer-term limit" : "Short-term limit";
  if (minutes % 1440 === 0) return `${minutes / 1440}-day limit`;
  if (minutes % 60 === 0) return `${minutes / 60}-hour limit`;
  return `${minutes}-minute limit`;
}

/** "plus" → "Plus": the plan as ChatGPT names it. */
const planLabel = (plan: string) =>
  plan.charAt(0).toUpperCase() + plan.slice(1);

/** "5-hour limit · 62% left". */
function windowFact(window: RateLimitWindow, longer: boolean) {
  return `${windowLimitLabel(window.windowDurationMins, longer)} · ${window.remainingPercent}% left`;
}

/**
 * The ChatGPT account panel. Settings passes the reader it shares with the
 * OpenAI card's status pill; on its own the panel reads the account itself.
 * A status line (state, email, plan), one main action, and a More menu for
 * the rest; usage shows as quiet fact rows.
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
  const [catalog, setCatalog] = useState<WorkspaceModelCatalog | null>(null);
  const [limits, setLimits] = useState<WorkspaceRateLimits | null>(null);
  const [moreOpen, setMoreOpen] = useState(false);
  const moreAnchor = useRef<HTMLButtonElement>(null);
  // Models and usage belong to one account.
  useEffect(() => {
    setCatalog(null);
    setLimits(null);
  }, [identity]);
  const disabled = busy || !status || status.loginInProgress;
  const login = () => void act(() => chatgptAccountClient.loginStart());
  const loadDetails = () =>
    void act(async () => {
      const account = identity;
      const [models, usage] = await Promise.all([
        chatgptAccountClient.models(),
        chatgptAccountClient.limits(),
      ]);
      // Models for an account that has since changed don't apply.
      if (!isCurrent(account)) return;
      setCatalog(models);
      setLimits(usage);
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
              {status.account.planType && (
                <span className="text-ink-muted">
                  · {planLabel(status.account.planType)}
                </span>
              )}
            </>
          ) : status ? (
            "Not signed in to ChatGPT."
          ) : (
            "Checking ChatGPT account…"
          )}
        </p>
        <div className="flex flex-wrap items-center gap-1.5">
          {signedIn ? (
            <Button disabled={disabled} onClick={loadDetails}>
              Models & usage
            </Button>
          ) : (
            <Button variant="primary" disabled={disabled} onClick={login}>
              Sign in to ChatGPT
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
            {signedIn && (
              <MenuItem disabled={disabled} onSelect={login}>
                Change account
              </MenuItem>
            )}
            <MenuItem disabled={busy} onSelect={() => void act(async () => {})}>
              Refresh
            </MenuItem>
            {signedIn && (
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
      {!!status?.existingAccounts?.length && (
        <div className="space-y-2 text-sm">
          <p>
            Your earlier Conversation and Review sign-ins use different
            accounts. Choose the account to use throughout Pipeline, or sign in
            again.
          </p>
          {status.existingAccounts.map((account) => (
            <Button
              key={account.source}
              className="mr-2"
              disabled={disabled}
              onClick={() =>
                void act(() =>
                  chatgptAccountClient.selectExisting({
                    source: account.source,
                  }),
                )
              }
            >
              Use {account.label} account
              {account.email ? ` (${account.email})` : ""}
            </Button>
          ))}
        </div>
      )}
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
      {limits && limits.buckets.length > 0 && (
        <dl
          aria-label="Usage"
          className="grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-ui-meta"
        >
          {limits.buckets.map((bucket, i) => (
            <Fragment key={bucket.limitId ?? i}>
              <dt className="text-ink-muted">
                {bucket.limitName ?? bucket.limitId ?? "Account"}
              </dt>
              <dd>
                {bucket.primary
                  ? windowFact(bucket.primary, false)
                  : "Current usage unavailable"}
                {bucket.secondary
                  ? `; ${windowFact(bucket.secondary, true)}`
                  : ""}
              </dd>
            </Fragment>
          ))}
        </dl>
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
