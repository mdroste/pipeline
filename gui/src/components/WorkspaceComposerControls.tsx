import {
  conversationProviders,
  providerName,
  isApiProvider,
  type ConversationProvider,
} from "../lib/workspaceProviders";
import { describeSelection, effortLabel } from "../lib/modelSelection";
import type { SecondChoice } from "../lib/secondModel";
import ModelIdField from "./ModelIdField";
import SecondModelSettings from "./workspace/SecondModelSettings";
import { useEffect, useRef, useState } from "react";
import Popover from "../ui/Popover";
import Tooltip from "../ui/Tooltip";
import Select from "../ui/Select";
import WorkspaceModelList from "./WorkspaceModelList";
import "./WorkspaceModelPicker.css";
import Skeleton from "../ui/Skeleton";
import { Icon } from "../ui/icons";
import { runtimeClient } from "../lib/workbench/runtimeClient";
import { dateLabel, dateTimeLabel } from "../lib/time";
import AccessControl, {
  AccessChoices,
  useInheritedMode,
  type AccessProps,
} from "./workspace/AccessControl";
import {
  BusyNote,
  ComposerChip,
  MODEL_CHIP_ATTRIBUTE,
} from "./workspace/composerChoices";
import type { AppPreferences } from "../lib/appPreferences";
import type {
  ClaudeRateLimit,
  WorkspaceAccountState,
  WorkspaceModel,
  WorkspaceRateLimits,
} from "../lib/workbench/runtimeTypes";

export interface AccountSummary {
  account: WorkspaceAccountState | null;
  limits: WorkspaceRateLimits | null;
}

/** Read on demand when the picker opens; either part may be unavailable. */
export async function loadAccountSummary(): Promise<AccountSummary> {
  const [account, limits] = await Promise.all([
    runtimeClient.accountState().catch(() => null),
    runtimeClient.rateLimits().catch(() => null),
  ]);
  return { account, limits };
}

/** Returns saved account-scoped observations, including reports from earlier app sessions. */
export function loadClaudeUsage(): Promise<ClaudeRateLimit | null> {
  return runtimeClient.claudeRateLimits().catch(() => null);
}

const accountLine = (account: WorkspaceAccountState | null) => {
  if (!account) return null;
  if (account.status === "signedOut") return "Not signed in to ChatGPT";
  if (account.status === "unsupported")
    return "This ChatGPT account type is not supported";
  const plan = account.planType
    ? account.planType.charAt(0).toUpperCase() + account.planType.slice(1)
    : null;
  return [account.email ?? "Signed in", plan].filter(Boolean).join(" · ");
};

const clockTime = (at: Date) =>
  at.toLocaleTimeString([], { hour: "numeric", minute: "2-digit" });

const resetsText = (resetsAt: number | null) => {
  if (!resetsAt) return "";
  // The account services report seconds; tolerate milliseconds.
  const at = new Date(resetsAt < 1e12 ? resetsAt * 1000 : resetsAt);
  const soon = at.getTime() - Date.now() < 24 * 60 * 60 * 1000;
  return ` · resets ${soon ? clockTime(at) : dateLabel(at)}`;
};

export const usageLine = (
  limits: WorkspaceRateLimits | null,
  now = Date.now(),
) => {
  if (!limits) return null;
  const lines = limits.buckets.flatMap((bucket) =>
    [bucket.primary, bucket.secondary].flatMap((window) => {
      if (!window) return [];
      const minutes = window.windowDurationMins;
      const label =
        minutes === 10080
          ? "weekly"
          : minutes && minutes % 60 === 0
            ? `${minutes / 60}-hour`
            : minutes
              ? `${minutes}-minute`
              : "usage";
      const prefix = bucket.limitName ? `${bucket.limitName}: ` : "";
      const reset = window.resetsAt
        ? window.resetsAt < 1e12
          ? window.resetsAt * 1000
          : window.resetsAt
        : null;
      if (reset && reset <= now)
        return [`${prefix}${label} usage needs updating`];
      return [
        `${prefix}${Math.round(window.remainingPercent)}% of your ${label} limit left${resetsText(window.resetsAt)}`,
      ];
    }),
  );
  return lines.length ? lines.join(" · ") : null;
};

const CLAUDE_WINDOWS: Record<string, string> = {
  five_hour: "5-hour ",
  seven_day: "weekly ",
  seven_day_opus: "weekly Opus ",
  seven_day_sonnet: "weekly Sonnet ",
};

/** `null` when there is no report, or its window has already reset. */
export const claudeUsageLine = (
  limit: ClaudeRateLimit | null,
  now = Date.now(),
) => {
  if (!limit || (limit.resetsAt && limit.resetsAt * 1000 <= now)) return null;
  const resets = resetsText(limit.resetsAt);
  const window = CLAUDE_WINDOWS[limit.rateLimitType ?? ""] ?? "";
  if (limit.status === "rejected") return `Usage limit reached${resets}`;
  if (limit.isUsingOverage || limit.rateLimitType === "overage")
    return `Using extra usage${resets}`;
  if (limit.usedPercent !== null)
    return `${Math.max(0, Math.round(100 - limit.usedPercent))}% of your ${window}limit left${resets}`;
  if (limit.status === "allowed_warning")
    return `Approaching your ${window}usage limit${resets}`;
  return `Within your usage limit${resets}`;
};

/** The model selector names the model and, when it has one, its thinking. */
export const modelChipText = (
  runtime: ConversationProvider,
  modelName: string,
  effort: string,
) =>
  [
    modelName === "Auto" ? `${providerName(runtime)} · Auto` : modelName,
    effort ? effortLabel(effort) : null,
  ]
    .filter(Boolean)
    .join(" · ");

interface Props {
  /** Separate selectors (the default), or every choice in one menu. */
  layout?: AppPreferences["composerControls"];
  models: WorkspaceModel[];
  model: string;
  effort: string;
  disabled: boolean;
  onChange: (model: string, effort: string) => void;
  loadAccount?: () => Promise<AccountSummary>;
  loadClaudeUsage?: () => Promise<ClaudeRateLimit | null>;
  runtime?: ConversationProvider;
  onRuntimeChange?: (runtime: ConversationProvider) => void;
  /** The Access selector; absent where the conversation cannot be changed. */
  access?: Omit<AccessProps, "disabled">;
  /** The model that gives second opinions. Null when none is chosen. */
  second?: SecondChoice | null;
  onSecondChange?: (second: SecondChoice | null) => void;
}

/**
 * The conversation's provider, model, thinking level and access, shared by
 * Send and follow-ups. By default the model selector holds the model and its
 * thinking, and Access has its own selector beside it; a preference folds
 * every choice into one menu. Saved choices stay visible as warnings and are
 * never silently replaced.
 */
export default function WorkspaceComposerControls({
  layout = "separate",
  ...props
}: Props) {
  return layout === "combined" ? (
    <CombinedControls {...props} />
  ) : (
    <SeparateControls {...props} />
  );
}

type ControlProps = Omit<Props, "layout">;

/** Account and usage reports, read each time the model menu opens. */
function useAccountDetails(
  open: boolean,
  runtime: ConversationProvider,
  loadAccount?: () => Promise<AccountSummary>,
  loadClaudeUsage?: () => Promise<ClaudeRateLimit | null>,
) {
  const [summary, setSummary] = useState<AccountSummary | null>(null);
  const [summaryState, setSummaryState] = useState<"idle" | "loading" | "done">(
    "idle",
  );
  useEffect(() => {
    if (!open || !loadAccount || runtime !== "codex") return;
    let live = true;
    setSummaryState((state) => (state === "done" ? state : "loading"));
    void loadAccount()
      .then((value) => {
        if (live) setSummary(value);
      })
      .catch(() => undefined)
      .finally(() => {
        if (live) setSummaryState("done");
      });
    return () => {
      live = false;
    };
  }, [open, loadAccount, runtime]);
  // Undefined until loaded. Reread on every open: replies update the report.
  const [claudeUsage, setClaudeUsage] = useState<
    ClaudeRateLimit | null | undefined
  >(undefined);
  useEffect(() => {
    if (!open || !loadClaudeUsage || runtime !== "claude") return;
    let live = true;
    void loadClaudeUsage()
      .catch(() => null)
      .then((value) => {
        if (live) setClaudeUsage(value);
      });
    return () => {
      live = false;
    };
  }, [open, loadClaudeUsage, runtime]);
  return { summary, summaryState, claudeUsage };
}

function AccountDetails({
  runtime,
  loadAccount,
  loadClaudeUsage,
  details: { summary, summaryState, claudeUsage },
}: {
  runtime: ConversationProvider;
  loadAccount?: () => Promise<AccountSummary>;
  loadClaudeUsage?: () => Promise<ClaudeRateLimit | null>;
  details: ReturnType<typeof useAccountDetails>;
}) {
  const account = accountLine(summary?.account ?? null);
  const usage = usageLine(summary?.limits ?? null);
  return (
    <>
      {runtime === "claude" && loadClaudeUsage && (
        <details className="workspace-model-account">
          <summary>
            Claude usage
            <Icon name="chevron-down" className="h-3.5 w-3.5" />
          </summary>
          {claudeUsage === undefined ? (
            <Skeleton label="Loading usage" lines={1} className="mt-2" />
          ) : claudeUsage ? (
            <>
              {(claudeUsage.windows ?? [claudeUsage]).map((window, index) => (
                <div className="mt-0.5" key={window.rateLimitType ?? index}>
                  <div>
                    {claudeUsageLine(window) ??
                      `${CLAUDE_WINDOWS[window.rateLimitType ?? ""] ?? ""}usage needs updating`}
                  </div>
                  <div className="text-ui-meta text-ink-muted">
                    Reported by Claude Code at{" "}
                    {dateTimeLabel(window.observedAt)}.
                  </div>
                </div>
              ))}
              <div className="mt-0.5 text-ui-meta text-ink-muted">
                Other Claude sessions may have used more since these reports.
              </div>
            </>
          ) : (
            <div className="mt-0.5 text-ui-meta text-ink-muted">
              Usage will appear after Claude’s next reply.
            </div>
          )}
        </details>
      )}
      {runtime === "codex" &&
        loadAccount &&
        (summaryState === "loading" || account || usage) && (
          <details className="workspace-model-account">
            <summary>
              Account &amp; usage
              <Icon name="chevron-down" className="h-3.5 w-3.5" />
            </summary>
            {summaryState === "loading" && !summary ? (
              <Skeleton label="Loading account" lines={1} className="mt-2" />
            ) : (
              <>
                {account && <div className="mt-0.5 truncate">{account}</div>}
                {usage && (
                  <div className="mt-0.5 text-ui-meta text-ink-muted">
                    {usage}
                  </div>
                )}
                {summary?.limits?.observedAt && (
                  <div className="text-ui-meta text-ink-muted">
                    Reported {dateTimeLabel(summary.limits.observedAt)}
                    {summary.limits.cached ? "; refresh unavailable." : "."}
                  </div>
                )}
              </>
            )}
          </details>
        )}
    </>
  );
}

/** Provider, model ID for API connections, and the catalog. */
function ModelPanel({
  runtime,
  onRuntimeChange,
  models,
  model,
  disabled,
  unknownModel,
  onChange,
  onChoose,
}: {
  runtime: ConversationProvider;
  onRuntimeChange?: (runtime: ConversationProvider) => void;
  models: WorkspaceModel[];
  model: string;
  disabled: boolean;
  unknownModel: boolean;
  onChange: (model: string, effort: string) => void;
  onChoose: (model: string) => void;
}) {
  return (
    <>
      <div className="workspace-model-picker-header">
        <span className="font-medium">Model</span>
        {onRuntimeChange ? (
          <Select
            label="Connection"
            value={runtime}
            disabled={disabled}
            options={[...conversationProviders]}
            onChange={(value) => onRuntimeChange(value as ConversationProvider)}
            className="workspace-model-provider"
          />
        ) : (
          <span className="text-ui-meta text-ink-muted">
            {providerName(runtime)}
          </span>
        )}
      </div>
      {isApiProvider(runtime) && (
        <p className="px-3 pb-2 text-ui-meta text-ink-muted">
          Billed per call through your saved connection.
        </p>
      )}
      {disabled && <BusyNote />}
      {isApiProvider(runtime) && (
        <ModelIdField
          model={model}
          disabled={disabled}
          onCommit={(next) => onChange(next, "")}
        />
      )}
      <WorkspaceModelList
        key={runtime}
        models={models}
        model={model}
        disabled={disabled}
        unknownModel={unknownModel}
        provider={providerName(runtime)}
        onChange={onChoose}
      />
    </>
  );
}

/** Thinking levels for the selected model, inside the model menu. */
function ThinkingChoice({
  selection,
  model,
  effort,
  disabled,
  onChange,
}: {
  selection: ReturnType<typeof describeSelection>;
  model: string;
  effort: string;
  disabled: boolean;
  onChange: (model: string, effort: string) => void;
}) {
  return (
    <div className="border-t border-line px-3 py-2.5">
      <div className="workspace-model-thinking">
        <span className="text-ui-label font-medium">Thinking</span>
        <Select
          label="Thinking"
          className="workspace-model-effort"
          value={effort}
          disabled={disabled || !selection.supported.length}
          onChange={(value) => onChange(model, value)}
          options={selection.effortOptions}
        />
      </div>
      {selection.thinkingHint && (
        <p className="mt-2 text-ui-meta text-ink-muted">
          {selection.thinkingHint}
        </p>
      )}
    </div>
  );
}

/** Every choice in one menu, kept as a preference. */
function CombinedControls({
  models,
  model,
  effort,
  disabled,
  onChange,
  loadAccount,
  loadClaudeUsage,
  runtime = "codex",
  onRuntimeChange,
  access,
  second = null,
  onSecondChange,
}: ControlProps) {
  const trigger = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const details = useAccountDetails(
    open,
    runtime,
    loadAccount,
    loadClaudeUsage,
  );
  const selection = describeSelection(models, model, effort, runtime);
  const { unknownModel, unknownEffort, shownEffort } = selection;
  const chip = [
    providerName(runtime),
    selection.modelName,
    shownEffort ? effortLabel(shownEffort) : null,
  ]
    .filter(Boolean)
    .join(" · ");
  const choose = (next: string) => {
    if (!disabled && next !== model) onChange(next, "");
  };
  // The menu holds Access too; its inherited mode is read when it opens.
  const savedMode = access?.savedMode ?? null;
  const inherited = useInheritedMode(
    open,
    access?.scope ?? "",
    savedMode,
    access?.loadInheritedMode,
  );
  return (
    <>
      <Tooltip label={chip}>
        <button
          ref={trigger}
          type="button"
          aria-haspopup="dialog"
          aria-expanded={open}
          aria-label={`Model and thinking: ${chip}`}
          data-warning={unknownModel || unknownEffort || undefined}
          {...{ [MODEL_CHIP_ATTRIBUTE]: "" }}
          onClick={() => setOpen((value) => !value)}
          className="workspace-model-chip"
        >
          {(unknownModel || unknownEffort) && (
            <Icon name="warning" className="h-4 w-4 shrink-0" />
          )}
          <span>{chip}</span>
          <Icon name="chevron-down" className="h-3.5 w-3.5 shrink-0" />
        </button>
      </Tooltip>
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={trigger}
        label="Model and thinking"
        side="top"
        align="start"
        width={360}
      >
        <ModelPanel
          runtime={runtime}
          onRuntimeChange={onRuntimeChange}
          models={models}
          model={model}
          disabled={disabled}
          unknownModel={unknownModel}
          onChange={onChange}
          onChoose={choose}
        />
        <ThinkingChoice
          selection={selection}
          model={model}
          effort={effort}
          disabled={disabled}
          onChange={onChange}
        />
        {onSecondChange && (
          <SecondModelSettings
            runtime={runtime}
            second={second}
            disabled={disabled}
            onSecondChange={onSecondChange}
          />
        )}
        <AccountDetails
          runtime={runtime}
          loadAccount={loadAccount}
          loadClaudeUsage={loadClaudeUsage}
          details={details}
        />
        {access && (
          <div className="border-t border-line">
            <AccessChoices
              {...access}
              inherited={inherited}
              disabled={disabled}
            />
          </div>
        )}
      </Popover>
    </>
  );
}

/** The model selector, with thinking inside it, and the Access selector. */
function SeparateControls({
  models,
  model,
  effort,
  disabled,
  onChange,
  loadAccount,
  loadClaudeUsage,
  runtime = "codex",
  onRuntimeChange,
  access,
  second = null,
  onSecondChange,
}: ControlProps) {
  const modelChip = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);
  const details = useAccountDetails(
    open,
    runtime,
    loadAccount,
    loadClaudeUsage,
  );
  const selection = describeSelection(models, model, effort, runtime);
  const modelText = modelChipText(
    runtime,
    selection.modelName,
    selection.shownEffort,
  );
  return (
    <>
      <ComposerChip
        buttonRef={modelChip}
        label={`Model: ${modelText}`}
        text={modelText}
        compact={selection.modelName}
        title={
          selection.thinkingHint
            ? `${modelText}. ${selection.thinkingHint}`
            : modelText
        }
        warning={selection.unknownModel || selection.unknownEffort}
        open={open}
        marker={MODEL_CHIP_ATTRIBUTE}
        onClick={() => setOpen((value) => !value)}
      />
      <Popover
        open={open}
        onClose={() => setOpen(false)}
        anchorRef={modelChip}
        label="Model and thinking"
        side="top"
        align="start"
        width={360}
      >
        <ModelPanel
          runtime={runtime}
          onRuntimeChange={onRuntimeChange}
          models={models}
          model={model}
          disabled={disabled}
          unknownModel={selection.unknownModel}
          onChange={onChange}
          onChoose={(next) => {
            if (disabled || next === model) return;
            // A new model resets thinking, so the menu stays open to set it.
            onChange(next, "");
          }}
        />
        <ThinkingChoice
          selection={selection}
          model={model}
          effort={effort}
          disabled={disabled}
          onChange={onChange}
        />
        {onSecondChange && (
          <SecondModelSettings
            runtime={runtime}
            second={second}
            disabled={disabled}
            onSecondChange={onSecondChange}
          />
        )}
        <AccountDetails
          runtime={runtime}
          loadAccount={loadAccount}
          loadClaudeUsage={loadClaudeUsage}
          details={details}
        />
      </Popover>
      {access && <AccessControl {...access} disabled={disabled} />}
    </>
  );
}
