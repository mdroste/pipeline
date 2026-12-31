import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";
import Tag from "../../ui/Tag";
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
  return <Tag tone="attention">Preview truncated</Tag>;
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
      <pre className="max-h-56 overflow-auto whitespace-pre-wrap rounded-ui-sm bg-surface px-2.5 py-2 font-mono leading-relaxed text-ink ring-1 ring-line">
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
  // The prompt can be long, so its text is on the page only while it is open.
  const [promptOpen, setPromptOpen] = useState(false);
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
      ? { label: "Working folder", path: request.working_directory }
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
      className="mb-2 overflow-hidden rounded-ui-md border border-line bg-sunken font-sans text-ui-meta text-ink"
    >
      <Facts layout="inline" className="px-3 py-2.5 text-ui-meta">
        <Fact label="Provider">
          <span
            title={
              request.local_endpoint
                ? `${request.provider_label} at ${request.local_endpoint}`
                : undefined
            }
          >
            {request.provider_label}{" "}
            <span className="text-ink-muted">· {connection}</span>
          </span>
        </Fact>
        {request.model_chosen_by ? (
          // The CLI picks this model. Name the one it is expected to pick and
          // who picks it; the log reports what it actually used.
          <Fact label="Model">
            <span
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
                    · {request.model_chosen_by}’s choice
                  </span>
                </>
              ) : (
                <>Chosen by {request.model_chosen_by}</>
              )}
            </span>
          </Fact>
        ) : (
          <Fact label="Model">
            <span className="font-mono">{localModelLabel(request.model)}</span>{" "}
            <span className="text-ink-muted">· {request.model_policy}</span>
          </Fact>
        )}
        <Fact label="Effort">{request.effort}</Fact>
        <Fact label="Tools">{tools}</Fact>
        <Fact label="Limits">
          <span
            title={`Timeout ${fmtCount(request.timeout_secs)} seconds, ${
              request.max_output_tokens == null
                ? "the provider’s default output limit"
                : `${fmtCount(request.max_output_tokens)} max output tokens`
            }`}
          >
            {formatDuration(request.timeout_secs)} ·{" "}
            {request.max_output_tokens == null
              ? "default output"
              : `${fmtTokens(request.max_output_tokens)} output`}
          </span>
        </Fact>
        <Fact label="Context">{context}</Fact>
      </Facts>

      {usage && hasTokenUsage(usage) && (
        <div className="border-t border-line px-3 py-2">
          <TokenUsage usage={usage} label="Tokens" />
        </div>
      )}

      <Fold
        title="Prompt"
        className="px-3"
        detail={
          <span className="inline-flex flex-wrap items-center gap-2">
            {fmtCount(request.prompt_chars)} chars
            {!promptOpen && (
              <TruncatedPreviewBadge truncated={hasTruncatedPreview} />
            )}
          </span>
        }
        onToggle={setPromptOpen}
      >
        {promptOpen && (
          <>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <p className="min-w-0 text-ink-muted">
                Shown in the order requests were sent.
                {hasTruncatedPreview &&
                  " Long fields are shortened. Copy prompt copies only the visible text."}
              </p>
              <Button
                size="sm"
                onClick={() => void copyText(requestText(request))}
              >
                Copy prompt
              </Button>
            </div>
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
          </>
        )}
      </Fold>

      {paths.length > 0 && (
        <Fold title="Folders" detail={paths.length} className="px-3">
          <Facts className="text-ui-meta">
            {paths.map(({ label, path }) => (
              <Fact key={`${label}:${path}`} label={label}>
                <span className="break-all font-mono">{displayPath(path)}</span>
              </Fact>
            ))}
          </Facts>
        </Fold>
      )}
    </section>
  );
}
