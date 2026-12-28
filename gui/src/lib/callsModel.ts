import type { PipelineConfig, StepConfig } from "./workflowTypes";

/** Which model steps can consult optional documents (StepConfig::reads_attachments). */
export function readsAttachments(step: StepConfig): boolean {
  return (
    step.kind !== "analyzer" &&
    (step.context?.attachments ??
      !!step.context?.include?.some(
        (selector) => selector.kind === "primary" && selector.parts.length > 0,
      ))
  );
}

export function acceptsAttachments(
  config: Pick<PipelineConfig, "steps">,
): boolean {
  return config.steps.some((step) => step.enabled && readsAttachments(step));
}

/** Whether the step gets the document overview, or runs only on what it says. */
function readsOverview(step: StepConfig): boolean {
  return (
    step.run_if?.kind === "survey_path" ||
    !!step.context?.include?.some((selector) => selector.kind === "survey")
  );
}

/**
 * Whether the workflow itself calls a model (PipelineConfig::calls_model in
 * the backend). A workflow of Pipeline checks alone needs no connected model.
 */
export function callsModel(config: Pick<PipelineConfig, "steps">): boolean {
  const enabled = config.steps.filter((step) => step.enabled);
  return (
    enabled.length === 0 ||
    enabled.some((step) => step.kind !== "analyzer" || readsOverview(step))
  );
}

/**
 * Whether a run makes the document overview first
 * (PipelineConfig::makes_overview in the backend). One that sets up no overview
 * and whose model steps get only what a Pipeline check hands them goes straight
 * to its steps. Otherwise a blank prompt means the default overview.
 */
export function makesOverview(
  config: Pick<PipelineConfig, "steps"> &
    Partial<
      Pick<
        PipelineConfig,
        "orientation_prompt" | "orientation_schema" | "context_cache"
      >
    >,
): boolean {
  const enabled = config.steps.filter((step) => step.enabled);
  const worksFromACheck = (step: StepConfig) =>
    !step.context?.include?.length &&
    config.steps.some(
      (other) => other.id === step.for_each?.artifact?.step && !!other.analyzer,
    );
  const unread =
    !config.orientation_prompt?.trim() &&
    !config.orientation_schema &&
    !config.context_cache?.enabled &&
    enabled.length > 0 &&
    enabled.every(
      (step) =>
        !readsOverview(step) &&
        (step.kind === "analyzer" || worksFromACheck(step)),
    );
  return callsModel(config) && !unread;
}
