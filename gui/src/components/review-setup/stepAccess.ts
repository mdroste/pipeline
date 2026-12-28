// What a review step reads, which tools it may use and what it produces, in
// researcher words. Review details (RunPreview) and the in-place step
// details on New review (StepDetails) describe steps through these helpers,
// so a step reads the same in both places.

import { reviewStepLabel } from "../../lib/autoReview";
import { readsAttachments } from "../../lib/callsModel";
import { reviewStage, reviewStages } from "../../lib/reviewStages";
import type { PipelineConfig, StepConfig } from "../../lib/workflowTypes";

/** Researcher names for a step's host tools; unknown tools keep their ID. */
const TOOL_LABELS: Record<string, string> = {
  WebSearch: "Web search",
  WebFetch: "Reads web pages",
  Read: "Reads files",
  Grep: "Reads files",
  Glob: "Reads files",
};

export function toolLabels(tools: string[]): string[] {
  return [...new Set(tools.map((tool) => TOOL_LABELS[tool] ?? tool))];
}

/** Each step's results as another step names them in "Reads". */
export function stepResultLabels(
  steps: PipelineConfig["steps"],
): Map<string, string> {
  return new Map(
    steps.map((step) => {
      const label = reviewStepLabel(step.id, step.label);
      return [
        step.id,
        label === step.label ? `${label} results` : `Results from “${label}”`,
      ];
    }),
  );
}

export function selectorLabel(
  selector: StepConfig["context"]["include"][number],
  stepResults: Map<string, string>,
): string {
  switch (selector.kind) {
    case "primary":
      return `Document ${selector.parts.join(", ")}`;
    case "survey":
      return "Document overview";
    case "named_input":
      return `Input: ${selector.key}`;
    case "step":
      return stepResults.get(selector.step) ?? `${selector.step} results`;
  }
}

/** A prepared review lists the actual inputs. Before launch the workflow
 *  describes what it could read if the researcher adds documents. */
export function stepReads(
  step: StepConfig,
  stepResults: Map<string, string>,
  attached?: boolean,
): string[] {
  const reads = step.context.include.map((selector) =>
    selectorLabel(selector, stepResults),
  );
  if (attached !== false && readsAttachments(step))
    reads.push(
      attached ? "Optional documents" : "Optional documents, if attached",
    );
  return reads.length ? reads : ["Nothing from the document"];
}

/** What a step produces, in one short phrase. */
export function stepOutputLabel(step: StepConfig): string {
  if (step.kind === "analyzer") return "A check report";
  const stage = reviewStage(step);
  if (stage) return reviewStages[stage].title;
  return step.output_schema ? "Structured findings" : "A written report";
}
