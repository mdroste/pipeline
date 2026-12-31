import { useId, type ReactNode } from "react";
import type { HostCheck } from "../lib/analyzers";
import type { BatchDocument } from "../lib/batchReview";
import { fileName } from "../lib/format";
import { PROVIDER_LABELS, type Provider } from "../lib/providers";
import type { RosterEntry } from "../lib/reviewModelTypes";
import type { ExecutionPlanStage } from "../lib/reviewTypes";
import type { UsageEstimate } from "../lib/usageEstimate";
import type { PipelineConfig } from "../lib/workflowTypes";
import Button from "../ui/Button";
import { Fact, Facts } from "../ui/Facts";
import Notice from "../ui/Notice";
import SectionHeading from "../ui/SectionHeading";
import AuthorNoteSummary from "./AuthorNoteSummary";
import BatchUsage from "./BatchUsage";
import PreparedModelTable from "./PreparedModelTable";
import RunUsageEstimate, { SUMMARY_NOTE } from "./RunUsageEstimate";
import BatchDocuments from "./review-setup/BatchDocuments";
import { inputKindLabel, range } from "./review-setup/estimateSummary";
import { AttachmentList } from "./review-setup/OptionalDocuments";
import { PangramSentText } from "./review-setup/PangramCheckRows";
import ReviewStepList from "./review-setup/ReviewStepList";
import { sameRosters, workflowCalls } from "./review-setup/reviewSteps";

export interface RunPreviewPlan {
  profileId: string;
  inputMode: string;
  inputInterpretation: string;
  stages: ExecutionPlanStage[];
  /** Every provider the run may call, as the readiness check counts them. */
  providers?: string[];
  orientationAgent?: string;
  /** The usage-limit backup, when it couldn't run right now. */
  backupUnavailable?: string | null;
  usageEstimate?: UsageEstimate;
  modelRoster?: RosterEntry[];
  hostChecks?: HostCheck[];
  /** Files in the selected folders that won’t fit in the Review’s copy. */
  inputNotices?: string[];
}

interface Props {
  /** The start is being queued. */
  busy?: boolean;
  error?: string | null;
  extraInputs?: Record<string, string>;
  attachments?: string[];
  workflowName?: string;
  authorNote?: string | null;
  onEditAuthorNote?: () => void;
  /** The editors receive the author's style examples from About you. */
  matchWriting?: boolean;
  plan: RunPreviewPlan;
  config: PipelineConfig;
  inputPath: string;
  batchCount?: number;
  batchDocuments?: BatchDocument[];
  /** Every review slot is busy, so this one waits in the queue. */
  queued?: boolean;
  /** Why this start is confirmed here instead of from the summary bar. */
  confirmReasons?: string[];
  onCancel: () => void;
  /** Opens the limits in Settings, and the privacy topic in Help. The
   *  tutorial has neither to open. */
  onLimits?: () => void;
  onPrivacy?: () => void;
  /** Opens a step in the designer; omitted while the start is being queued. */
  onConfigure?: (stageId?: string) => void;
  /** Starts the prepared review; without it the details only inform. */
  onRun?: () => void;
  /** The tutorial draws its own stand-in for the sheet around the details. */
  embedded?: boolean;
  /** A Pangram Check covers the appendices too. */
  sendsAppendices?: boolean;
}

/** A folder's name too, whose path may end in a separator. */
const inputName = (path: string) =>
  fileName(path.replace(/[\\/]+$/, "")) || "No input";

function Section({ children }: { children: ReactNode }) {
  return <div className="mt-5">{children}</div>;
}

function providerList(providers: string[]): string {
  const list = providers
    .map((provider) => PROVIDER_LABELS[provider as Provider] ?? provider)
    .join(", ");
  return list.charAt(0).toUpperCase() + list.slice(1);
}

/** Review details once the review is prepared: the estimate, the steps and what
 * each reads, the models, and what will be sent, with the prepared start in
 * the footer. The caller supplies the sheet; the tutorial passes `embedded`
 * and gets a stand-in frame. */
export default function RunPreview({
  busy = false,
  error,
  extraInputs,
  attachments = [],
  workflowName,
  authorNote,
  onEditAuthorNote,
  matchWriting = false,
  plan,
  config,
  inputPath,
  batchCount = 1,
  batchDocuments,
  queued = false,
  confirmReasons = [],
  onCancel,
  onLimits,
  onPrivacy,
  onConfigure,
  onRun,
  embedded = false,
  sendsAppendices = false,
}: Props) {
  const titleId = useId();
  const inputInterpretation =
    plan.inputInterpretation?.trim() || plan.inputMode || "input";
  const allPlans = batchDocuments?.map((document) => document.plan) ?? [plan];
  const networkChecks = [
    ...new Map(
      allPlans
        .flatMap((p) => p.hostChecks ?? [])
        .map((check) => [JSON.stringify(check), check]),
    ).values(),
  ].filter((check) => check.networkServices.length > 0);
  const batched = !!batchDocuments || batchCount > 1;
  // The list of what to check gives every warning, so nothing repeats them.
  const confirming = confirmReasons.length > 0;
  const [callsLow, callsHigh] = workflowCalls(config, plan.modelRoster);
  // A batch lists its models once when every document has the same ones.
  const shared =
    !batchDocuments || sameRosters(allPlans.map((p) => p.modelRoster));
  const roster = shared ? allPlans[0]?.modelRoster : undefined;
  const startLabel = busy
    ? batched || queued
      ? "Adding…"
      : "Starting…"
    : batched
      ? `Add ${batchCount} ${batchCount === 1 ? "review" : "reviews"} to queue`
      : queued
        ? "Add to queue"
        : "Start review";

  const body = (
    <div className="min-h-0 flex-1 overflow-auto px-4 py-4">
      {confirming && (
        <Notice
          tone="warning"
          role="status"
          title="Check before starting."
          className="mb-4"
        >
          <ul className="list-disc pl-4">
            {confirmReasons.map((reason) => (
              <li key={reason}>{reason}</li>
            ))}
          </ul>
        </Notice>
      )}
      <p id={titleId} className="break-words text-ui-label text-ink">
        <span className="font-medium">
          {batchCount > 1 ? `${batchCount} documents` : inputName(inputPath)}
        </span>
        <span className="text-ink-muted">
          {" · "}
          {batchDocuments
            ? [
                ...new Set(
                  allPlans.map((p) =>
                    inputKindLabel(p.inputInterpretation || p.inputMode),
                  ),
                ),
              ].join(" · ")
            : inputKindLabel(inputInterpretation)}
        </span>
      </p>
      {!batchDocuments &&
        !confirming &&
        plan.inputNotices?.map((notice) => (
          <Notice key={notice} variant="inline" tone="warning" className="mt-2">
            {notice}
          </Notice>
        ))}
      {error && (
        <Notice tone="error" role="alert" className="mt-3">
          {error}
        </Notice>
      )}

      <Facts className="mt-3">
        {batchDocuments ? (
          <BatchUsage
            documents={batchDocuments}
            disabled={busy}
            onLimits={onLimits}
          />
        ) : plan.usageEstimate ? (
          <RunUsageEstimate
            estimate={plan.usageEstimate}
            roster={plan.modelRoster}
            batchCount={batchCount}
            warn={!confirming}
            disabled={busy}
            onLimits={onLimits}
          />
        ) : (
          <Fact label="Estimated use">
            <p className="font-medium">
              About {range(callsLow * batchCount, callsHigh * batchCount)} model
              calls
            </p>
            <p className={SUMMARY_NOTE}>
              Based on the workflow. Usage and cost estimates are unavailable.
            </p>
          </Fact>
        )}
        <Fact label="Workflow">{workflowName || plan.profileId}</Fact>
        {matchWriting && (
          <Fact label="Your writing">
            Editors match your writing
            <p className={SUMMARY_NOTE}>
              They receive your style notes and passages from the papers you
              marked in About you, not your background.
            </p>
          </Fact>
        )}
      </Facts>

      <Section>
        <ReviewStepList
          config={config}
          prepared={{
            roster,
            orientationAgent: plan.orientationAgent,
            attached: attachments.length > 0,
            instructed: !!authorNote,
          }}
          diagram={!embedded}
          onConfigure={busy ? undefined : onConfigure}
        />
      </Section>
      <Section>
        {shared && <PreparedModelTable entries={roster} />}
        {batchDocuments && <BatchDocuments documents={batchDocuments} />}
      </Section>

      {authorNote && (
        <Section>
          <AuthorNoteSummary
            note={authorNote}
            batchCount={batchCount}
            onEdit={onEditAuthorNote}
          />
        </Section>
      )}
      {!authorNote && onEditAuthorNote && (
        <Button
          variant="link"
          size="sm"
          onClick={onEditAuthorNote}
          className="mt-3"
        >
          Add instructions for reviewers
        </Button>
      )}

      <Section>
        <SectionHeading level={3} className="mb-2">
          What will be sent
        </SectionHeading>
        <Facts>
          {attachments.length > 0 && (
            <Fact label="Optional documents">
              <AttachmentList paths={attachments} />
              <p className={SUMMARY_NOTE}>
                {batched && "Every review in the batch shares these files. "}
                The estimate excludes extracting and reading optional documents.
              </p>
            </Fact>
          )}
          {extraInputs &&
            Object.entries(extraInputs).map(
              ([key, path]) =>
                path && (
                  <Fact
                    key={key}
                    label={
                      config.extraction?.extra_inputs?.find(
                        (slot) => slot.key === key,
                      )?.label || key
                    }
                  >
                    <span className="break-all">{path}</span>
                  </Fact>
                ),
            )}
          <Fact label="Providers">
            {providerList(
              batchDocuments
                ? [
                    ...new Set(
                      batchDocuments.flatMap(
                        ({ plan }) => plan.providers ?? [],
                      ),
                    ),
                  ]
                : (plan.providers ?? []),
            ) ||
              (allPlans.some((p) => !p.providers)
                ? "Unavailable"
                : "No model providers")}

            {!batchDocuments && plan.backupUnavailable && (
              <Notice variant="inline" tone="warning" className="mt-1">
                Your backup, {providerList([plan.backupUnavailable])}, isn’t
                connected. If you reach a usage limit, this review stops.
              </Notice>
            )}
          </Fact>
        </Facts>
      </Section>
      {networkChecks.length > 0 && (
        <section
          aria-label="Pipeline checks that use the network"
          className="mt-5"
        >
          <Notice tone="warning" title="Lookups outside your AI provider">
            <ul className="mt-1 space-y-1 text-ui-meta leading-5">
              {networkChecks.map((check) => (
                <li key={JSON.stringify(check)}>
                  <span className="font-medium">{check.stepLabel}</span>{" "}
                  contacts {check.networkServices.join(" and ")}. Sends:{" "}
                  {check.networkPayload}
                  {check.analyzer === "Pangram Check" && inputPath && (
                    <PangramSentText
                      path={inputPath}
                      appendices={sendsAppendices}
                    />
                  )}
                </li>
              ))}
            </ul>
          </Notice>
        </section>
      )}

      {onPrivacy && (
        <Button
          size="sm"
          variant="link"
          className="mt-3"
          disabled={busy}
          onClick={onPrivacy}
        >
          Data and privacy
        </Button>
      )}
    </div>
  );
  const footer = (
    <footer className="flex shrink-0 items-center justify-end gap-2 border-t border-line px-4 py-3">
      {/* The sheet's own header closes it; the tutorial's stand-in has none. */}
      {embedded && (
        <Button disabled={busy} onClick={onCancel}>
          Close
        </Button>
      )}
      {onRun && (
        <Button
          variant="primary"
          onKeyDown={(event) => {
            if (event.nativeEvent.isComposing || event.keyCode === 229)
              event.preventDefault();
          }}
          onClick={onRun}
          disabled={busy}
          data-review-tour="start-review"
        >
          {startLabel}
        </Button>
      )}
    </footer>
  );
  if (embedded)
    return (
      <section
        role="region"
        aria-label="Review details"
        data-review-tour="run-preview"
        className="fixed inset-y-0 right-0 z-ui-pane-overlay flex w-[min(37.5rem,100%)] flex-col border-l border-line bg-surface text-ink shadow-ui-3"
      >
        <header className="ui-overlay-header shrink-0">
          <h2 className="min-w-0 truncate text-ui-title font-semibold">
            Review details
          </h2>
        </header>
        {body}
        {footer}
      </section>
    );
  return (
    <div
      className="flex h-full min-h-0 flex-col"
      data-review-tour="run-preview"
      aria-describedby={titleId}
    >
      {body}
      {footer}
    </div>
  );
}
