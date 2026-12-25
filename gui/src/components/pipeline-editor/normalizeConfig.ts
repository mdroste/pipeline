// Fills in the fields an older saved workflow can lack.
import type { PipelineConfig } from "../../lib/workflowTypes";

export function normalizeConfig(config: PipelineConfig): PipelineConfig {
  return {
    ...config,
    // The field remains in the wire format for compatibility with existing
    // profiles, but orientation is now a required workflow stage.
    use_orientation: true,
    steps: (config.steps ?? []).map((step) => ({
      ...step,
      after: step.after ?? [],
      context: step.context ?? { include: [] },
    })),
    merge: config.merge ?? { enabled: true, prompt: "", agents: [] },
    outputs: config.outputs ?? {},
    context_cache: config.context_cache ?? { enabled: false },
    extraction: config.extraction ?? { method: "" },
    orientation_prompt: config.orientation_prompt ?? "",
    orientation_schema: config.orientation_schema ?? null,
    parallel_context_template: config.parallel_context_template ?? "",
    variables: config.variables ?? [],
  };
}
