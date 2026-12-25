import { Fragment, useEffect, useState, type ReactNode } from "react";
import {
  chatgptAccountClient,
  PLAN_USE_OFF,
} from "../../lib/chatgptAccountClient";
import { afterSignIn } from "../../lib/chatgptNotes";
import { reviewConnectionId } from "../../lib/connections";
import type { DepsReport } from "../../lib/settingsTypes";
import { Button, SegmentedControl } from "../../ui";
import ConnectionPill from "../settings/ConnectionPill";
import CredentialField from "../settings/CredentialField";
import { ReviewSaveState } from "../settings/SaveState";
import ReportIssueLink from "../ReportIssueLink";
import ClaudePlanDialog from "../ClaudePlanDialog";
// CredentialField's layout classes; Settings may not have opened yet.
import "../SettingsPage.css";
import {
  API_PROVIDERS,
  connectionRows,
  connectionSummary,
  savedApiProviders,
  type ApiKeyField,
  type ConnectionRow,
} from "./guide";
import type { GuideStatus } from "./useGuideStatus";

/** Renders `code` spans in a row's detail as commands. */
function withCommands(text: string): ReactNode {
  return text
    .split("`")
    .map((part, index) =>
      index % 2 ? (
        <code key={index}>{part}</code>
      ) : (
        <Fragment key={index}>{part}</Fragment>
      ),
    );
}

/**
 * Connects a model in place: the ChatGPT sign-in, a check of the Claude Code
 * sign-in made in Terminal with the Claude plan notice, and an API key saved
 * with Settings' own field. A saved key counts as connected only after a live
 * check. Other connection
 * choices stay in Settings → Models.
 */
export default function ConnectionsStep({
  dependencies,
  dependenciesLoading,
  onCheckDependencies,
  onOpenConnections,
  onOpenExampleReview,
  status,
  headingId,
}: {
  dependencies: DepsReport | null;
  dependenciesLoading: boolean;
  onCheckDependencies: () => void;
  onOpenConnections: (target?: string) => void;
  onOpenExampleReview: () => void;
  status: GuideStatus;
  headingId: string;
}) {
  const { chatgpt, settings, apiCheck, keySave } = status;
  const rows = connectionRows({
    dependencies,
    dependenciesLoading,
    account: status.account,
    accountError: status.accountError,
    apiCheck,
    settings,
  });
  const settled = rows.some(
    (row) => row.state === "connected" || row.state === "checking",
  );
  const saved = settings ? savedApiProviders(settings) : [];
  useEffect(() => void afterSignIn(chatgpt.status), [chatgpt.status]);
  const [addingKey, setAddingKey] = useState(false);
  const [planNotice, setPlanNotice] = useState(false);
  const [field, setField] = useState<ApiKeyField>("anthropic_api_key");
  const provider = API_PROVIDERS.find((item) => item.field === field)!;
  // Claude and OpenAI reviews keep their subscription until the researcher
  // chooses the API key connection; a key saved here never changes that.
  const reviewsUseKey =
    !settings ||
    ["anthropic-api", "openai-api", "google-api"].includes(
      reviewConnectionId(settings, provider.provider),
    );

  const actions = (row: ConnectionRow): ReactNode => {
    switch (row.id) {
      case "chatgpt":
        if (row.state === "connected") return null;
        if (status.accountError)
          return <Button onClick={() => chatgpt.poll()}>Retry</Button>;
        return chatgpt.status?.pendingLogin ? (
          <Button
            disabled={chatgpt.busy}
            onClick={() =>
              void chatgpt.act(() =>
                chatgptAccountClient.loginCancel({
                  ...chatgpt.status!.pendingLogin,
                }),
              )
            }
          >
            Cancel sign-in
          </Button>
        ) : (
          <Button
            disabled={
              chatgpt.busy || !chatgpt.status || chatgpt.status.loginInProgress
            }
            onClick={() =>
              void chatgpt.act(() => chatgptAccountClient.loginStart())
            }
          >
            {chatgpt.status?.account.unsupportedAccountType === PLAN_USE_OFF
              ? "Turn on plan use"
              : "Continue with ChatGPT"}
          </Button>
        );
      case "claude":
        if (row.state === "confirmation-needed")
          return (
            <Button onClick={() => setPlanNotice(true)}>Review notice</Button>
          );
        return row.state === "connected" ? null : (
          <Button disabled={dependenciesLoading} onClick={onCheckDependencies}>
            {dependenciesLoading ? "Checking…" : "Check again"}
          </Button>
        );
      case "api":
        return (
          <>
            {saved.length > 0 && row.state !== "connected" && (
              <Button
                disabled={apiCheck?.checking}
                onClick={status.verifyApiKeys}
              >
                {apiCheck?.checking ? "Checking API keys…" : "Verify API keys"}
              </Button>
            )}
            <Button
              aria-expanded={addingKey}
              disabled={!settings}
              onClick={() => setAddingKey(!addingKey)}
            >
              {saved.length ? "Manage keys" : "Add a key"}
            </Button>
          </>
        );
      case "local":
        return row.state === "connected" ? null : (
          <Button variant="link" onClick={() => onOpenConnections(row.target)}>
            Set up in Settings
          </Button>
        );
    }
  };

  return (
    <section
      aria-labelledby={headingId}
      className="relative flex flex-col gap-4"
    >
      {/* The step's pill names it on screen; this takes focus on arrival. */}
      <h3 id={headingId} tabIndex={-1} className="sr-only">
        Connect a model
      </h3>
      {/* On screen only while something is left to do; the rows show the rest. */}
      <p
        role="status"
        className={
          settled
            ? "sr-only"
            : "rounded-ui-md bg-sunken px-3 py-2 text-ui-label"
        }
      >
        {connectionSummary(rows)}
      </p>
      <ul
        aria-label="Model connections"
        className="divide-y divide-line rounded-ui-md border border-line"
      >
        {rows.map((row) => (
          <li key={row.id} className="px-3 py-2.5">
            <div className="flex flex-wrap items-start gap-x-3 gap-y-2">
              <div className="min-w-[12rem] flex-1">
                <p className="flex flex-wrap items-center gap-2 text-ui-label font-medium">
                  {row.name}
                  {row.state && <ConnectionPill state={row.state} />}
                </p>
                <p className="text-ui-meta text-ink-muted">{row.use}</p>
                {row.detail && (
                  <p className="mt-0.5 text-ui-meta text-ink-muted">
                    {withCommands(row.detail)}
                  </p>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {actions(row)}
              </div>
            </div>
            {row.id === "chatgpt" &&
              chatgpt.error &&
              chatgpt.error !== chatgpt.status?.error &&
              !status.accountError && (
                <p role="alert" className="mt-2 text-ui-label text-danger">
                  {chatgpt.error}
                  <ReportIssueLink />
                </p>
              )}
            {row.id === "api" && addingKey && settings && (
              <div className="mt-3 space-y-2 rounded-ui-md bg-sunken p-3">
                <SegmentedControl
                  label="API key provider"
                  value={field}
                  options={API_PROVIDERS.map((item) => ({
                    value: item.field,
                    label: item.label,
                  }))}
                  onChange={setField}
                />
                <ReviewSaveState.Provider
                  value={{
                    pending: keySave?.pending,
                    error: keySave?.error,
                    retry: keySave?.retry,
                    pendingCredentials: keySave ? [keySave.field] : [],
                  }}
                >
                  <CredentialField
                    key={field}
                    label={`${provider.label} API key`}
                    settingKey={field}
                    value={settings[field] ?? ""}
                    onSave={(value) => status.saveApiKey(field, value)}
                  />
                </ReviewSaveState.Provider>
                {keySave?.error && keySave.field === field && (
                  <p role="alert" className="text-ui-label text-danger">
                    Couldn’t save the key: {keySave.error}
                  </p>
                )}
                {!reviewsUseKey && settings[field]?.trim() && (
                  <p className="text-ui-meta text-ink-muted">
                    Conversations can use this key now. Reviews keep your{" "}
                    {provider.provider === "claude" ? "Claude" : "ChatGPT"}{" "}
                    sign-in until you choose the API key connection in Settings
                    → Models.
                  </p>
                )}
              </div>
            )}
          </li>
        ))}
      </ul>
      <ClaudePlanDialog
        open={planNotice}
        pending={status.planSave?.pending}
        error={status.planSave?.error}
        onClose={() => setPlanNotice(false)}
        onConfirm={() =>
          void status.answerClaudePlan(true).then((saved) => {
            if (!saved) return;
            setPlanNotice(false);
            // Readiness counts the Claude plan from now on.
            onCheckDependencies();
          })
        }
      />
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <Button variant="link" onClick={() => onOpenConnections()}>
          More options in Settings → Models
        </Button>
        <span className="ml-auto text-ui-label text-ink-muted">
          Not ready yet?{" "}
          <Button
            variant="link"
            className="align-baseline"
            onClick={onOpenExampleReview}
          >
            Try an example first
          </Button>
        </span>
      </div>
    </section>
  );
}
