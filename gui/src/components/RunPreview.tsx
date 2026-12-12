import PreparedModelTable from "./PreparedModelTable";
import AuthorNoteSummary from "./AuthorNoteSummary";
import { useMemo, type ReactNode } from "react";
import type { PipelineConfig, StepConfig } from "../lib/workflowTypes";
import type { RosterEntry } from "../lib/reviewModelTypes";
import type { ExecutionPlanStage } from "../lib/pipelineHelpers";
import useModalDialog from "../hooks/useModalDialog";
import {
  adaptiveAgentCount as getAdaptiveAgentCount,
  adaptiveAgentCountLabel,
  adaptiveAgentRange as getAdaptiveAgentRange,
  isAutoReview,
} from "../lib/autoReview";
import { PROVIDER_LABELS, type Provider } from "../lib/providers";
import BatchUsage from "./BatchUsage";
import type { BatchDocument } from "../lib/batchReview";
import RunUsageEstimate, { SUMMARY_NOTE, SummaryRow } from "./RunUsageEstimate";
import type { UsageEstimate } from "../lib/usageEstimate";
import type { HostCheck } from "../lib/analyzers";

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
  batch?: boolean;
  busy?: boolean;
  error?: string | null;
  details?: ReactNode;
  extraInputs?: Record<string, string>;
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
  onCancel: () => void;
  onRun: () => void;
  /** The containing tutorial owns keyboard focus; the preview looks identical. */
  embedded?: boolean;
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

function selectorLabel(
  selector: StepConfig["context"]["include"][number],
  stepLabels: Map<string, string>,
): string {
  switch (selector.kind) {
    case "primary":
      return `Document ${selector.parts.join(", ")}`;
    case "survey":
      return "Document overview";
    case "named_input":
      return `Input: ${selector.key}`;
    case "step":
      return `${stepLabels.get(selector.step) ?? selector.step} results`;
  }
}

function declaredUnits(step: StepConfig): { minimum: number; maximum: number } {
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
  stepLabels: Map<string, string>,
): AccessRow {
  if (step.kind === "analyzer") {
    return {
      id: step.id,
      label: step.label,
      providers: ["Pipeline check (no model call)"],
      unitLabel: "runs on this computer",
      reads: [],
      tools: [],
      conditional: !!step.run_if,
    };
  }
  const units = declaredUnits(step);
  const reads = step.context.include.map((selector) =>
    selectorLabel(selector, stepLabels),
  );
  return {
    id: step.id,
    label: step.label,
    providers: step.agents,
    unitLabel:
      units.maximum > units.minimum
        ? `up to ${units.maximum} calls`
        : `${units.minimum} call${units.minimum === 1 ? "" : "s"}`,
    reads: reads.length > 0 ? reads : ["Nothing from the document"],
    tools: step.tools,
    conditional: !!step.run_if,
  };
}

export default function RunPreview({
  batch = false,
  busy = false,
  error,
  details,
  extraInputs,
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
  onCancel,
  onRun,
  embedded = false,
}: Props) {
  const dialogRef = useModalDialog<HTMLDivElement>(() => {
    if (!busy) onCancel();
  }, !embedded);
  const steps = config.steps.filter((step) => step.enabled);
  const conditionalSteps = steps.filter((step) => !!step.run_if).length;
  const autoAssembled = isAutoReview(config);
  const adaptiveCount = getAdaptiveAgentCount(config);
  const adaptiveRange = getAdaptiveAgentRange(config);
  const adaptiveCountLabel = adaptiveAgentCountLabel(
    adaptiveCount,
    adaptiveRange,
  );
  const specialistDonor = steps.find(
    (step) => step.phase === "parallel" && step.kind !== "analyzer",
  );
  const specialistProviders = Math.max(1, specialistDonor?.agents.length ?? 0);
  const adaptiveMinimum = adaptiveCount ?? adaptiveRange.totalMin;
  const adaptiveMaximum = adaptiveCount ?? adaptiveRange.totalMax;
  const adaptiveCallLabel = countRange(
    adaptiveMinimum * specialistProviders,
    adaptiveMaximum * specialistProviders,
  );
  const accessRows = useMemo(() => {
    const stepLabels = new Map(
      config.steps.map((step) => [step.id, step.label]),
    );
    const rows: AccessRow[] = [];
    if (config.use_orientation) {
      rows.push({
        id: "orientation",
        label: "Document bundle preparation",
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
        label: "Adaptive agents",
        providers: specialistDonor?.agents ?? [],
        unitLabel: `${adaptiveCallLabel} calls`,
        reads: (specialistDonor?.context.include ?? []).map((selector) =>
          selectorLabel(selector, stepLabels),
        ),
        tools:
          specialistDonor?.tools.filter((tool) => tool === "WebSearch") ?? [],
      });
    };
    for (const step of steps) {
      if (step.id === "auto_synthesis" || step.phase === "sequential")
        insertAdaptiveRows();
      const row = fixedAccessRow(step, stepLabels);
      if (autoAssembled && step.id === "auto_synthesis") {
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
    config.use_orientation,
    config.extraction.extra_inputs,
    plan.orientationAgent,
    specialistDonor,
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
        specialistProviders +
        Number(config.merge.enabled && specialistProviders > 1);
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
    const perDocumentMinimum = minimumUnits + Number(config.use_orientation);
    const perDocumentMaximum =
      maximumUnits + (config.use_orientation ? (autoAssembled ? 3 : 1) : 0);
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
    config.use_orientation,
    specialistProviders,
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
  const stepsLabel = (count: number) =>
    `${count} step${count === 1 ? "" : "s"}`;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-[var(--ui-scrim)] sm:p-5"
      role="presentation"
    >
      <div
        ref={dialogRef}
        role={embedded ? "region" : "dialog"}
        aria-modal={embedded ? undefined : true}
        data-review-tour="run-preview"
        aria-labelledby="run-preview-title"
        tabIndex={-1}
        className="ui-overlay-frame flex max-h-[100dvh] max-sm:h-full max-sm:!rounded-none sm:max-h-[calc(100dvh-2.5rem)] w-full max-w-3xl flex-col overflow-hidden"
      >
        <div className="ui-overlay-body min-h-0 flex-1 overflow-auto">
          <button
            type="button"
            data-autofocus
            disabled={busy}
            onClick={onCancel}
            className="ui-button ui-button--link mb-3"
          >
            Back
          </button>
          <h1 id="run-preview-title" className="text-xl font-semibold text-ink">
            {batch ? "Preview batch" : "Ready to start"}
          </h1>
          <p className="mt-1 break-words text-ui-label text-ink-muted">
            {batchCount > 1 ? `${batchCount} documents` : basename(inputPath)} ·{" "}
            {batchDocuments
              ? [
                  ...new Set(
                    allPlans.map((p) => p.inputInterpretation || p.inputMode),
                  ),
                ]
                  .join(" · ")
                  .replaceAll("_", " ")
              : inputInterpretation.replaceAll("_", " ")}
          </p>
          {!batchDocuments &&
            plan.inputNotices?.map((notice) => (
              <p key={notice} className="mt-2 text-xs leading-5 text-warning">
                {notice}
              </p>
            ))}

          {authorNote && (
            <div className="mt-5">
              <AuthorNoteSummary
                note={authorNote}
                batchCount={batchCount}
                onEdit={onEditAuthorNote}
              />
            </div>
          )}

          {error && (
            <p role="alert" className="ui-notice ui-notice--error mt-3">
              {error}
            </p>
          )}
          <dl className="mt-6 space-y-4">
            <SummaryRow label="Review design">
              {designName || plan.profileId}
            </SummaryRow>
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
              {autoAssembled
                ? `${stepsLabel(steps.length)} + ${adaptiveCountLabel} specialists chosen for each document`
                : conditionalSteps > 0
                  ? `${stepsLabel(steps.length - conditionalSteps)} + ${conditionalSteps} conditional`
                  : stepsLabel(steps.length)}
            </SummaryRow>
          </dl>
          {details}
          <h2 className="mt-5 border-t border-line pt-4 text-base font-semibold text-ink">
            What will be sent
          </h2>
          <dl className="mt-3 space-y-3">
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
              className="ui-notice ui-notice--warning mt-5"
            >
              <h2 className="text-sm font-semibold text-warning">
                Lookups outside your AI provider
              </h2>
              <ul className="mt-1 space-y-1 text-xs leading-5 text-warning">
                {networkChecks.map((check) => (
                  <li key={JSON.stringify(check)}>
                    <span className="font-medium">{check.stepLabel}</span>{" "}
                    contacts {check.networkServices.join(" and ")}. Sends:{" "}
                    {check.networkPayload}
                  </li>
                ))}
              </ul>
            </section>
          )}

          <section
            aria-label="Data and privacy"
            className="mt-3 text-sm text-ink-muted"
          >
            <h2 className="font-medium text-ink">Data and privacy</h2>
            <p className="mt-1">
              Each provider receives the document and files its steps can read.
              Web searches send queries to external services. Reports and
              supporting files stay on this computer until you delete them.
            </p>
          </section>
          {!batchDocuments && <PreparedModelTable entries={plan.modelRoster} />}

          {!authorNote && onEditAuthorNote && (
            <button
              type="button"
              onClick={onEditAuthorNote}
              className="mt-5 rounded text-sm text-gray-600 underline underline-offset-2 focus-visible:ring-2 focus-visible:ring-gray-400 dark:text-gray-300"
            >
              Add a note from the author
            </button>
          )}

          <dl className="mt-5 border-t border-line pt-4 space-y-3">
            {batchDocuments ? (
              <BatchUsage documents={batchDocuments} />
            ) : plan.usageEstimate ? (
              <RunUsageEstimate
                estimate={plan.usageEstimate}
                batchCount={batchCount}
              />
            ) : (
              <SummaryRow label="Estimated use">
                <p>{workLabel} model calls</p>
                <p className={SUMMARY_NOTE}>
                  Based on the design. Usage and cost estimates are unavailable.
                </p>
              </SummaryRow>
            )}
          </dl>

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
                      {providerList(row.providers)} · {row.unitLabel}
                      {row.conditional ? " · conditional" : ""}
                    </p>
                  </div>
                  {row.reads.length > 0 && (
                    <p className={SUMMARY_NOTE}>
                      Reads: {row.reads.join(" · ")}
                    </p>
                  )}
                  {row.tools.length > 0 && (
                    <p className={SUMMARY_NOTE}>
                      Tools: {row.tools.join(", ")}
                    </p>
                  )}
                </li>
              ))}
            </ul>
          </details>
        </div>

        <footer className="ui-overlay-footer !mt-0 shrink-0 border-t border-line px-4 py-3">
          <button
            type="button"
            onKeyDown={(event) => {
              if (event.nativeEvent.isComposing || event.keyCode === 229)
                event.preventDefault();
            }}
            onClick={onRun}
            disabled={busy}
            data-review-tour="start-review"
            className="ui-button ui-button--primary"
          >
            {busy
              ? "Queueing…"
              : batch || batchDocuments || batchCount > 1
                ? `Queue ${batchCount} review${batchCount === 1 ? "" : "s"}`
                : queued
                  ? "Add to queue"
                  : "Start review"}
          </button>
        </footer>
      </div>
    </div>
  );
}
