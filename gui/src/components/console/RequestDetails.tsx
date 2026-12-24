import { Icon } from "../../ui/icons";
import Button from "../../ui/Button";
import { useState } from "react";
import type {
  LlmRequestDetails,
  TokenTotals,
} from "../../lib/reviewRuntimeTypes";
import {
  fmtTokens,
  fmtCount,
  hasTokenUsage,
  requestText,
} from "../../lib/consolePresentation";
import { localModelLabel } from "../../lib/localModels";
import { displayPath } from "../../lib/displayPath";
import TokenUsage from "./TokenUsage";
import { formatDuration } from "../../lib/format";

function TruncatedPreviewBadge({ truncated }: { truncated?: boolean }) {
  if (!truncated) return null;
  return (
    <span className="rounded bg-warning-soft px-1.5 py-px text-ui-meta font-medium uppercase tracking-ui-label text-warning">
      Preview truncated
    </span>
  );
}

function Fact({
  label,
  title,
  children,
}: {
  label: string;
  title?: string;
  children: React.ReactNode;
}) {
  return (
    <div className="min-w-0 max-w-full">
      <dt className="text-ink-muted">{label}</dt>
      <dd className="truncate text-ink" title={title}>
        {children}
      </dd>
    </div>
  );
}

type RequestPanel = "prompt" | "paths" | null;

function PanelToggle({
  open,
  onClick,
  children,
}: {
  open: boolean;
  onClick: () => void;
  children: React.ReactNode;
}) {
  return (
    <button
      onClick={onClick}
      aria-expanded={open}
      className={`flex items-center gap-1.5 rounded-md px-2 py-1 transition-colors ${
        open
          ? "bg-raised text-ink shadow-ui-1 ring-1 ring-line"
          : "text-ink-muted hover:bg-sunken hover:text-ink"
      }`}
    >
      <Icon
        name="chevron-right"
        className={`h-2.5 w-2.5 transition-transform ${open ? "rotate-90" : ""}`}
      />
      {children}
    </button>
  );
}

function PromptSection({
  title,
  truncated,
  text,
}: {
  title: string;
  truncated?: boolean;
  text: string;
}) {
  return (
    <section>
      <div className="mb-1 flex items-center gap-2 text-ink-muted">
        <span>{title}</span>
        <TruncatedPreviewBadge truncated={truncated} />
      </div>
      <pre className="max-h-56 overflow-auto whitespace-pre-wrap rounded-md bg-surface px-2.5 py-2 font-mono leading-relaxed text-ink ring-1 ring-line">
        {text}
      </pre>
    </section>
  );
}

export default function RequestDetails({
  request,
  usage,
  copyText,
}: {
  request: LlmRequestDetails;
  usage?: TokenTotals;
  copyText: (text: string) => Promise<boolean>;
}) {
  const [panel, setPanel] = useState<RequestPanel>(null);
  const toggle = (next: Exclude<RequestPanel, null>) =>
    setPanel((current) => (current === next ? null : next));
  // The same words as the prepared model table, never "transport" or "CLI".
  const connection =
    request.provider === "local"
      ? "Local server"
      : request.transport === "api"
        ? "API connection"
        : "Account connection";
  const tools = request.tools.length > 0 ? request.tools.join(", ") : "None";
  const context = [
    request.pdf_attached ? "PDF" : null,
    request.shared_context
      ? `${fmtTokens(request.shared_context_chars)} chars shared`
      : null,
    request.write_enabled ? "Writes files" : "Read-only",
  ]
    .filter(Boolean)
    .join(" · ");
  const paths = [
    request.working_directory
      ? { label: "Working directory", path: request.working_directory }
      : null,
    ...request.read_directories.map((path) => ({ label: "Read", path })),
    request.write_directory
      ? { label: "Write", path: request.write_directory }
      : null,
  ].filter((entry): entry is { label: string; path: string } => entry != null);
  const hasTruncatedPreview = Boolean(
    request.prompt_truncated ||
    request.system_prompt_truncated ||
    request.shared_context_truncated,
  );

  return (
    <section
      aria-label="Request details"
      className="mb-2 overflow-hidden rounded-lg border border-line bg-sunken font-sans text-xs text-ink"
    >
      <dl className="flex flex-wrap gap-x-6 gap-y-2 px-3 py-2.5">
        <Fact
          label="Provider"
          title={`${request.provider_label} · ${connection}${request.local_endpoint ? ` at ${request.local_endpoint}` : ""}`}
        >
          {request.provider_label}{" "}
          <span className="text-ink-muted">· {connection}</span>
        </Fact>
        {request.model_chosen_by ? (
          // The CLI picks this model. Name the one it is expected to pick and
          // who picks it; the log reports what it actually used.
          <Fact
            label="Model"
            title={
              request.model
                ? `${request.model}, expected: ${request.model_chosen_by} chooses the model and reports it when the call finishes`
                : `${request.model_chosen_by} chooses the model and reports it when the call finishes`
            }
          >
            {request.model ? (
              <>
                <span className="font-mono">{request.model}</span>{" "}
                <span className="text-ink-muted">
                  · {request.model_chosen_by}'s choice
                </span>
              </>
            ) : (
              <>Chosen by {request.model_chosen_by}</>
            )}
          </Fact>
        ) : (
          <Fact
            label="Model"
            title={`${localModelLabel(request.model)} (${request.model_policy})`}
          >
            <span className="font-mono">{localModelLabel(request.model)}</span>{" "}
            <span className="text-ink-muted">· {request.model_policy}</span>
          </Fact>
        )}
        <Fact label="Effort">{request.effort}</Fact>
        <Fact label="Tools" title={tools}>
          {tools}
        </Fact>
        <Fact
          label="Limits"
          title={`Timeout ${fmtCount(request.timeout_secs)} seconds; ${
            request.max_output_tokens == null
              ? "provider default output limit"
              : `${fmtCount(request.max_output_tokens)} max output tokens`
          }`}
        >
          {formatDuration(request.timeout_secs)} ·{" "}
          {request.max_output_tokens == null
            ? "default output"
            : `${fmtTokens(request.max_output_tokens)} output`}
        </Fact>
        <Fact label="Context" title={context}>
          {context}
        </Fact>
      </dl>

      {usage && hasTokenUsage(usage) && (
        <div className="border-t border-line px-3 py-2">
          <TokenUsage usage={usage} label="Tokens" />
        </div>
      )}

      <div className="flex flex-wrap items-center gap-1 border-t border-line px-1.5 py-1">
        <PanelToggle open={panel === "prompt"} onClick={() => toggle("prompt")}>
          Prompt
          <span className="tabular-nums text-ink-muted">
            {fmtCount(request.prompt_chars)} chars
          </span>
          {panel !== "prompt" && (
            <TruncatedPreviewBadge truncated={hasTruncatedPreview} />
          )}
        </PanelToggle>
        {paths.length > 0 && (
          <PanelToggle open={panel === "paths"} onClick={() => toggle("paths")}>
            Execution paths
            <span className="tabular-nums text-ink-muted">{paths.length}</span>
          </PanelToggle>
        )}
        {panel === "prompt" && (
          <Button
            variant="quiet"
            size="sm"
            onClick={() => void copyText(requestText(request))}
            className="ml-auto"
          >
            Copy prompt
          </Button>
        )}
      </div>

      {panel === "prompt" && (
        <div className="space-y-3 border-t border-line px-3 py-2.5">
          <p className="text-ink-muted">
            Shown in the order requests were sent.
            {hasTruncatedPreview &&
              " Long fields are shortened; Copy prompt copies only the visible text."}
          </p>
          {request.system_prompt && (
            <PromptSection
              title={`System prompt${
                request.system_prompt_chars !== undefined
                  ? ` (${fmtCount(request.system_prompt_chars)} characters)`
                  : ""
              }`}
              truncated={request.system_prompt_truncated}
              text={request.system_prompt}
            />
          )}
          {request.shared_context && (
            <PromptSection
              title={`Shared context (${fmtCount(request.shared_context_chars)} characters)`}
              truncated={request.shared_context_truncated}
              text={request.shared_context}
            />
          )}
          <PromptSection
            title={`Task prompt (${fmtCount(request.prompt_chars)} characters)`}
            truncated={request.prompt_truncated}
            text={request.prompt}
          />
        </div>
      )}

      {panel === "paths" && (
        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-1 border-t border-line px-3 py-2.5">
          {paths.map(({ label, path }) => (
            <div key={`${label}:${path}`} className="contents">
              <dt className="text-ink-muted">{label}</dt>
              <dd className="break-all font-mono text-ink">
                {displayPath(path)}
              </dd>
            </div>
          ))}
        </dl>
      )}
    </section>
  );
}
