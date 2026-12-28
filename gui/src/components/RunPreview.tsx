import { makesOverview as runMakesOverview } from "../lib/callsModel";
import { AttachmentList } from "./review-setup/OptionalDocuments";
import { isBookkeeping } from "../lib/analyzers";
import { PangramSentText } from "./review-setup/PangramCheckRows";
import { reviewStage, MAX_REVIEW_GROUPS } from "../lib/reviewStages";
import PreparedModelTable from "./PreparedModelTable";
import AuthorNoteSummary from "./AuthorNoteSummary";
import { useId, useMemo } from "react";
import type { PipelineConfig, StepConfig } from "../lib/workflowTypes";
import type { RosterEntry } from "../lib/reviewModelTypes";
import type { ExecutionPlanStage } from "../lib/reviewTypes";
import { buildProgressStages, numberedStages } from "../lib/progressStages";
import { STAGE_LABELS } from "../lib/stageLabels";
import {
  adaptiveAgentCount as getAdaptiveAgentCount,
  adaptiveAgentCountLabel,
  adaptiveAgentRange as getAdaptiveAgentRange,
  isAutoReview,
  reviewStepLabel,
} from "../lib/autoReview";
import { PROVIDER_LABELS, type Provider } from "../lib/providers";
import BatchUsage from "./BatchUsage";
import type { BatchDocument } from "../lib/batchReview";
import RunUsageEstimate, { SUMMARY_NOTE, SummaryRow } from "./RunUsageEstimate";
import type { UsageEstimate } from "../lib/usageEstimate";
import type { HostCheck } from "../lib/analyzers";
import Button from "../ui/Button";
import Notice from "../ui/Notice";
import { inputKindLabel } from "./review-setup/estimateSummary";
import {
  stepReads,
  stepResultLabels,
  toolLabels,
} from "./review-setup/stepAccess";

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
  designName?: string;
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
  /** Starts the prepared review; without it the details only inform. */
  onRun?: () => void;
  /** The tutorial draws its own stand-in for the sheet around the details. */
  embedded?: boolean;
  /** A Pangram Check covers the appendices too. */
  sendsAppendices?: boolean;
}

function basename(path: string): string {
  const parts = path.replaceAll("\\", "/").split("/").filter(Boolean);
  return parts[parts.length - 1] || "No input";
}

function providerList(providers: string[]): string {
  const list = providers
    .map((provider) => PROVIDER_LABELS[provider as Provider] ?? provider)
    .join(", ");
  return list.charAt(0).toUpperCase() + list.slice(1);
}

function declaredUnits(step: StepConfig): { minimum: number; maximum: number } {
  if (reviewStage(step) === "checked-findings")
    return { minimum: 0, maximum: MAX_REVIEW_GROUPS };
  if (reviewStage(step) === "ranked-findings")
    return { minimum: 0, maximum: 1 };
  const providers = Math.max(step.agents.length, 1);
  const maximumItems = step.for_each ? Math.max(step.for_each.max, 1) : 1;
  return {
    minimum: step.for_each || step.run_if ? 0 : providers,
    maximum: providers * maximumItems,
  };
}

function countRange(low: number, high: number): string {
  return low === high ? String(low) : `${low}–${high}`;
}

interface AccessRow {
  id: string;
  label: string;
  providers: string[];
  unitLabel: string;
  reads: string[];
  tools: string[];
  conditional?: boolean;
}

function fixedAccessRow(
  step: StepConfig,
  stepResults: Map<string, string>,
  hasAttachments: boolean,
): AccessRow {
  if (step.kind === "analyzer") {
    return {
      id: step.id,
      label: step.label,
      providers: [
        step.analyzer?.id === "pangram_check"
          ? "Pangram, on your account"
          : "Runs on this computer, no model",
      ],
      unitLabel: "",
      reads: [],
      tools: [],
      conditional: !!step.run_if,
    };
  }
  const units = declaredUnits(step);
  return {
    id: step.id,
    label: reviewStepLabel(step.id, step.label),
    providers: step.agents,
    unitLabel:
      reviewStage(step) === "checked-findings"
        ? `up to ${units.maximum} groups at once`
        : reviewStage(step) === "ranked-findings"
          ? "up to 1 call"
          : units.maximum > units.minimum
            ? `up to ${units.maximum} calls`
            : `${units.minimum} call${units.minimum === 1 ? "" : "s"}`,
    reads: stepReads(step, stepResults, hasAttachments),
    tools: toolLabels(step.tools),
    conditional: !!step.run_if,
  };
}

/** Review details: today's preview content (the plan, what each step reads,
 * the providers, the estimate) shown in New review's side sheet, with the
 * prepared start in its footer. The caller supplies the sheet; the tutorial
 * passes `embedded` and gets a stand-in frame. */
export default function RunPreview({
  busy = false,
  error,
  extraInputs,
  attachments = [],
  designName,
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
  onRun,
  embedded = false,
  sendsAppendices = false,
}: Props) {
  const titleId = useId();
  const steps = config.steps.filter((step) => step.enabled);
  const autoAssembled = isAutoReview(config);
  const previewSteps = useMemo(
    () =>
      autoAssembled && plan.stages.length
        ? numberedStages(
            buildProgressStages({
              state: { kind: "idle" },
              plan: plan.stages,
            }).stages,
          ).filter((stage) => stage.number != null)
        : [],
    [autoAssembled, plan.stages],
  );
  const adaptiveCount = getAdaptiveAgentCount(config);
  const adaptiveRange = getAdaptiveAgentRange(config);
  const adaptiveCountLabel = adaptiveAgentCountLabel(
    adaptiveCount,
    adaptiveRange,
  );
  const specialistDonor = steps.find(
    (step) => step.phase === "parallel" && step.kind !== "analyzer",
  );
  // Specialists inherit file access from the first parallel reviewer. Their
  // models can be assigned separately, as recorded in the prepared plan.
  const specialistProviders = useMemo(() => {
    const assigned = plan.modelRoster
      ?.filter((entry) => entry.stage === "adaptive")
      .map((entry) => entry.provider);
    return assigned?.length ? assigned : (specialistDonor?.agents ?? []);
  }, [plan.modelRoster, specialistDonor]);
  const modelsPerSpecialist = Math.max(1, specialistProviders.length);
  const adaptiveMinimum = adaptiveCount ?? adaptiveRange.totalMin;
  const adaptiveMaximum = adaptiveCount ?? adaptiveRange.totalMax;
  const adaptiveCallLabel = countRange(
    adaptiveMinimum * modelsPerSpecialist,
    adaptiveMaximum * modelsPerSpecialist,
  );
  const makesOverview = runMakesOverview(config);
  const hasAttachments = attachments.length > 0;
  const accessRows = useMemo(() => {
    const stepResults = stepResultLabels(config.steps);
    const rows: AccessRow[] = [];
    if (makesOverview) {
      rows.push({
        id: "orientation",
        label: STAGE_LABELS.orienting,
        providers: plan.orientationAgent ? [plan.orientationAgent] : [],
        unitLabel: autoAssembled ? "1–3 calls" : "1 call",
        reads: [
          "The document",
          ...(autoAssembled
            ? (config.extraction.extra_inputs ?? []).map(
                (slot) => `Input: ${slot.key}`,
              )
            : []),
        ],
        tools: [],
      });
    }
    let inserted = false;
    const insertAdaptiveRows = () => {
      if (!autoAssembled || inserted) return;
      inserted = true;
      rows.push({
        id: "auto_adaptive_agents",
        label: "Subject and method specialists",
        providers: specialistProviders,
        unitLabel: `${adaptiveCallLabel} calls`,
        reads: specialistDonor
          ? stepReads(specialistDonor, stepResults, hasAttachments)
          : [],
        tools: toolLabels(
          specialistDonor?.tools.filter((tool) => tool === "WebSearch") ?? [],
        ),
      });
    };
    for (const step of steps) {
      if (step.phase === "sequential") insertAdaptiveRows();
      if (isBookkeeping(step)) continue;
      const row = fixedAccessRow(step, stepResults, hasAttachments);
      if (
        autoAssembled &&
        (reviewStage(step) === "checked-findings" ||
          (step.id === "auto_synthesis" &&
            !steps.some((s) => reviewStage(s) === "checked-findings")))
      ) {
        row.reads.push(`Specialist results (${adaptiveCountLabel})`);
      }
      rows.push(row);
    }
    insertAdaptiveRows();
    if (authorNote) {
      for (const row of rows) {
        if (
          row.id === "orientation" ||
          row.id === "auto_adaptive_agents" ||
          steps.some((step) => step.id === row.id && step.kind !== "analyzer")
        )
          row.reads.unshift("Additional instructions");
      }
    }
    return rows;
  }, [
    adaptiveCallLabel,
    adaptiveCountLabel,
    authorNote,
    autoAssembled,
    config.steps,
    makesOverview,
    hasAttachments,
    config.extraction.extra_inputs,
    plan.orientationAgent,
    specialistDonor,
    specialistProviders,
    steps,
  ]);
  const summary = useMemo(() => {
    let minimumUnits = 0;
    let maximumUnits = 0;
    for (const step of steps) {
      // Pipeline checks run on this computer and make no provider call.
      if (step.kind === "analyzer") continue;
      const units = declaredUnits(step);
      minimumUnits += units.minimum;
      maximumUnits += units.maximum;
    }
    if (autoAssembled) {
      const callsPerSpecialist =
        modelsPerSpecialist +
        Number(config.merge.enabled && modelsPerSpecialist > 1);
      minimumUnits += adaptiveMinimum * callsPerSpecialist;
      maximumUnits += adaptiveMaximum * callsPerSpecialist;
    }
    if (config.merge.enabled) {
      for (const step of steps.filter(
        (candidate) => candidate.agents.length > 1,
      )) {
        minimumUnits += step.for_each ? 0 : 1;
        maximumUnits += step.for_each ? Math.max(step.for_each.max, 1) : 1;
      }
    }
    const perDocumentMinimum = minimumUnits + Number(makesOverview);
    const perDocumentMaximum =
      maximumUnits + (makesOverview ? (autoAssembled ? 3 : 1) : 0);
    return {
      minimumUnits: perDocumentMinimum * batchCount,
      maximumUnits: perDocumentMaximum * batchCount,
    };
  }, [
    adaptiveMaximum,
    adaptiveMinimum,
    autoAssembled,
    batchCount,
    config.merge.enabled,
    makesOverview,
    modelsPerSpecialist,
    steps,
  ]);
  const workLabel = countRange(summary.minimumUnits, summary.maximumUnits);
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
  const stepList = autoAssembled
    ? previewSteps.map((stage) => ({ id: stage.id, label: stage.label }))
    : steps.map((step) => ({
        id: step.id,
        label: `${reviewStepLabel(step.id, step.label)}${step.run_if ? " (only when needed)" : ""}`,
      }));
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
      {confirmReasons.length > 0 && (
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
          {batchCount > 1 ? `${batchCount} documents` : basename(inputPath)}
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
        plan.inputNotices?.map((notice) => (
          <p key={notice} className="mt-2 text-xs leading-5 text-warning">
            {notice}
          </p>
        ))}
      {error && (
        <Notice tone="error" role="alert" className="mt-3">
          {error}
        </Notice>
      )}

      <dl className="mt-4 space-y-3">
        {batchDocuments ? (
          <BatchUsage documents={batchDocuments} />
        ) : plan.usageEstimate ? (
          <RunUsageEstimate
            estimate={plan.usageEstimate}
            roster={plan.modelRoster}
            batchCount={batchCount}
          />
        ) : (
          <SummaryRow label="Estimated use">
            <p className="font-medium">About {workLabel} model calls</p>
            <p className={SUMMARY_NOTE}>
              Based on the workflow. Usage and cost estimates are unavailable.
            </p>
          </SummaryRow>
        )}
        <SummaryRow label="Workflow">{designName || plan.profileId}</SummaryRow>
        {matchWriting && (
          <SummaryRow label="Your writing">
            Editors match your writing
            <p className={SUMMARY_NOTE}>
              They receive your style notes and passages from the papers you
              marked in About you, not your background.
            </p>
          </SummaryRow>
        )}
        <SummaryRow label="Steps">
          {stepList.length > 0 ? (
            <ol
              aria-label="Review steps"
              className="list-decimal space-y-1 pl-5 marker:text-ink-muted"
            >
              {stepList.map((step) => (
                <li key={step.id}>{step.label}</li>
              ))}
            </ol>
          ) : (
            "No steps"
          )}
          {autoAssembled && (
            <p className={SUMMARY_NOTE}>
              Pipeline selects {adaptiveCountLabel} subject and method
              specialists for each document.
            </p>
          )}
        </SummaryRow>
      </dl>

      {authorNote && (
        <div className="mt-5">
          <AuthorNoteSummary
            note={authorNote}
            batchCount={batchCount}
            onEdit={onEditAuthorNote}
          />
        </div>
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

      <h3 className="mt-5 border-t border-line pt-4 text-ui-body font-semibold text-ink">
        What will be sent
      </h3>
      <dl className="mt-3 space-y-3">
        {hasAttachments && (
          <SummaryRow label="Optional documents">
            <AttachmentList paths={attachments} />
            <p className={SUMMARY_NOTE}>
              {batched && "Every review in the batch shares these files. "}
              The estimate excludes extracting and reading optional documents.
            </p>
          </SummaryRow>
        )}
        {extraInputs &&
          Object.entries(extraInputs).map(
            ([key, path]) =>
              path && (
                <SummaryRow
                  key={key}
                  label={
                    config.extraction?.extra_inputs?.find(
                      (slot) => slot.key === key,
                    )?.label || key
                  }
                >
                  <span className="break-all">{path}</span>
                </SummaryRow>
              ),
          )}
        <SummaryRow label="Providers">
          {providerList(
            batchDocuments
              ? [
                  ...new Set(
                    batchDocuments.flatMap(({ plan }) => plan.providers ?? []),
                  ),
                ]
              : (plan.providers ?? []),
          ) ||
            (allPlans.some((p) => !p.providers)
              ? "Unavailable"
              : "No model providers")}

          {!batchDocuments && plan.backupUnavailable && (
            <p className="mt-1 text-xs leading-5 text-warning">
              Your backup, {providerList([plan.backupUnavailable])}, isn’t
              connected. If you reach a usage limit, this review stops.
            </p>
          )}
        </SummaryRow>
      </dl>
      {networkChecks.length > 0 && (
        <section
          aria-label="Pipeline checks that use the network"
          className="mt-5"
        >
          <Notice tone="warning" title="Lookups outside your AI provider">
            <ul className="mt-1 space-y-1 text-xs leading-5">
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

      <section
        aria-label="Data and privacy"
        className="mt-4 text-ui-label text-ink-muted"
      >
        <h3 className="font-medium text-ink">Data and privacy</h3>
        <p className="mt-1">
          Each provider receives the document and files its steps can read. Web
          searches send queries to external services. Reports and supporting
          files stay on this computer until you delete them.
        </p>
      </section>
      {!batchDocuments && <PreparedModelTable entries={plan.modelRoster} />}

      <details className="mt-6 border-t border-line py-3">
        <summary className="cursor-pointer text-ui-label font-medium text-ink">
          Steps and what each can read
        </summary>
        <ul className="mt-2 divide-y divide-line">
          {accessRows.map((row) => (
            <li key={row.id} className="py-2.5">
              <div className="flex flex-wrap items-baseline justify-between gap-x-4">
                <p className="text-ui-label font-medium text-ink">
                  {row.label}
                </p>
                <p className="text-ui-meta text-ink-muted">
                  {[
                    providerList(row.providers),
                    row.unitLabel,
                    row.conditional ? "only when needed" : "",
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
              </div>
              {row.reads.length > 0 && (
                <p className={SUMMARY_NOTE}>Reads: {row.reads.join(" · ")}</p>
              )}
              {row.tools.length > 0 && (
                <p className={SUMMARY_NOTE}>Tools: {row.tools.join(", ")}</p>
              )}
            </li>
          ))}
        </ul>
      </details>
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
