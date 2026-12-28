import {
  reviewStage,
  reviewMode,
  reviewStages,
  MAX_REVIEW_GROUPS,
} from "../../lib/reviewStages";
import { PROVIDER_LABELS, type Provider } from "../../lib/providers";
import { readsAttachments } from "../../lib/callsModel";
import type {
  PipelineConfig,
  PrimaryArtifactPart,
  StepConfig,
} from "../../lib/workflowTypes";

function naturalList(items: string[]): string {
  if (items.length === 0) return "";
  if (items.length === 1) return items[0];
  if (items.length === 2) return `${items[0]} and ${items[1]}`;
  return `${items.slice(0, -1).join(", ")}, and ${items[items.length - 1]}`;
}

function providerLabel(provider: string): string {
  return PROVIDER_LABELS[provider as Provider] ?? provider;
}

function isIssuesSchema(
  schema: Record<string, unknown> | null | undefined,
): boolean {
  if (!schema || schema.type !== "object") return false;
  const properties = schema.properties;
  return (
    !!properties && typeof properties === "object" && "issues" in properties
  );
}

function stepLabel(id: string, config: PipelineConfig): string {
  return config.steps.find((step) => step.id === id)?.label ?? id;
}

function inputDescriptions(step: StepConfig, config: PipelineConfig): string[] {
  const labels = new Map(
    config.steps.map((candidate) => [candidate.id, candidate.label]),
  );
  const descriptions: string[] = [];

  for (const selector of step.context.include) {
    if (selector.kind === "primary") {
      const allDocumentParts: PrimaryArtifactPart[] = [
        "text",
        "structure",
        "visuals",
        "source",
      ];
      const hasFullDocument = allDocumentParts.every((part) =>
        selector.parts.includes(part),
      );
      if (hasFullDocument) {
        descriptions.push("the full primary input");
        continue;
      }
      if (selector.parts.includes("text"))
        descriptions.push("readable input text");
      if (selector.parts.includes("structure"))
        descriptions.push("document structure");
      if (selector.parts.includes("visuals"))
        descriptions.push("pages and figures");
      if (selector.parts.includes("source"))
        descriptions.push("the original source");
    }
    if (selector.kind === "survey") descriptions.push("the document overview");
    if (selector.kind === "named_input")
      descriptions.push(`the “${selector.key}” input`);
    if (selector.kind === "step") {
      const producer = labels.get(selector.step) ?? selector.step;
      if (selector.parts.includes("report"))
        descriptions.push(`the ${producer} report`);
      if (selector.parts.includes("files"))
        descriptions.push(`files from ${producer}`);
    }
  }

  if (readsAttachments(step)) descriptions.push("any optional documents");
  return descriptions;
}

export interface StepSummary {
  sentence: string;
  compact: string;
  maxCalls: number;
}

/** Describe the effective step configuration without exposing config jargon. */
export function describeStep(
  step: StepConfig,
  config: PipelineConfig,
): StepSummary {
  const providers = step.agents.length
    ? naturalList(step.agents.map(providerLabel))
    : "the review’s default provider";
  const timing =
    step.phase === "parallel"
      ? "Runs independently"
      : "Runs after its selected dependencies";
  const condition =
    step.run_if?.kind === "output_matches"
      ? " when an upstream report matches its condition"
      : step.run_if?.kind === "survey_path"
        ? " when the document overview matches its condition"
        : "";
  const inputs = inputDescriptions(step, config);
  const receives = inputs.length
    ? `Receives ${naturalList(inputs)}.`
    : "Receives no review files.";
  const stage = reviewStage(step);
  const output = stage
    ? (reviewMode(step.output_schema?.["x-pipeline-review-mode"])
        ?.description ?? reviewStages[stage].description)
    : isIssuesSchema(step.output_schema)
      ? "Produces structured issues JSON."
      : step.output_schema
        ? "Produces schema-validated JSON."
        : "Produces a report.";
  const maxUnits =
    stage === "checked-findings"
      ? MAX_REVIEW_GROUPS
      : (step.for_each?.max ?? 1);
  const agentCount = Math.max(1, step.agents.length);
  const maxCalls = maxUnits * agentCount;
  const fanOutSource = step.for_each?.artifact;
  const fanOut = !step.for_each
    ? ""
    : fanOutSource
      ? ` Runs once per item from ${stepLabel(fanOutSource.step, config)}, up to ${step.for_each.max} items.`
      : ` Runs once per file matching ${step.for_each.glob}, up to ${step.for_each.max} files.`;
  const calls =
    stage === "ranked-findings"
      ? "One provider call if there are findings to rank."
      : maxCalls === 1
        ? "One provider call before retries."
        : `Up to ${maxCalls} provider calls before retries.`;
  const disabled = step.enabled ? "" : "Disabled. ";

  return {
    sentence: `${disabled}${timing}${condition} using ${providers}. ${receives} ${output}${fanOut} ${calls}`,
    // The list's section header says when a step runs, its toggle whether it
    // is on, and its chips who runs it; the row adds only a multi-call count.
    compact: maxCalls === 1 ? "" : `Up to ${maxCalls} calls`,
    maxCalls,
  };
}
