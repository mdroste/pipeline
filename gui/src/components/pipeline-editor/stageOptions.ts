import {
  adaptiveAgentCount,
  adaptiveAgentCountLabel,
  adaptiveAgentRange,
  isAutoReview,
} from "../../lib/autoReview";
import type { PipelineConfig } from "../../lib/workflowTypes";
import { stepSelection } from "../../lib/workflowOverview";
import type { SelectOption } from "../../ui/Select";

/** The picker's entry for the schema browser, which is not a stage. */
export const SCHEMAS_STAGE = "schemas";

/** The picker also lists stages absent from the execution graph, including
 *  disabled reviewers, and in Advanced the schemas of every stage. */
export function stageOptions(
  config: PipelineConfig,
  advanced: boolean,
): SelectOption[] {
  const options: SelectOption[] = [
    {
      value: "extraction",
      label: "Input and PDF reading",
      description: "Setup",
    },
    {
      value: "orientation",
      label: "Prepare the document",
      description: "Setup",
    },
  ];
  for (const phase of ["parallel", "sequential"] as const) {
    const steps = config.steps.filter((s) => s.phase === phase);
    for (const step of steps)
      options.push({
        value: stepSelection(step.id),
        label: step.label,
        description: [
          phase === "parallel" ? "Parallel" : "Sequential",
          !step.enabled && "Disabled",
        ]
          .filter(Boolean)
          .join(" · "),
      });
    if (phase === "parallel") {
      if (isAutoReview(config))
        options.push({
          value: "auto_adaptive_agents",
          label: "Specialists",
          description: `${adaptiveAgentCountLabel(
            adaptiveAgentCount(config),
            adaptiveAgentRange(config),
          )} for each document`,
        });
      if (steps.some((s) => s.agents.length > 1))
        options.push({
          value: "merge",
          label: "Merge (auto)",
          description: config.merge.enabled ? "Combine results" : "Disabled",
        });
    }
  }
  if (advanced)
    options.push({
      value: SCHEMAS_STAGE,
      label: "Schemas",
      description: "Output formats",
    });
  return options;
}
