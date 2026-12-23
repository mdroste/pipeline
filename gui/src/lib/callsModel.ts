import type { PipelineConfig } from "./workflowTypes";

/**
 * Whether the workflow itself calls a model (PipelineConfig::calls_model in
 * the backend). A workflow of Pipeline checks alone makes no document overview
 * and needs no connected model.
 */
export function callsModel(config: Pick<PipelineConfig, "steps">): boolean {
  const enabled = config.steps.filter((step) => step.enabled);
  return (
    enabled.length === 0 ||
    enabled.some(
      (step) =>
        step.kind !== "analyzer" ||
        step.run_if?.kind === "survey_path" ||
        step.context?.include?.some((selector) => selector.kind === "survey"),
    )
  );
}
