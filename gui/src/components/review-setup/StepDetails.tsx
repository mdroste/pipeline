import type { PipelineConfig, StepConfig } from "../../lib/workflowTypes";
import {
  adaptiveAgentCount,
  adaptiveAgentCountLabel,
  adaptiveAgentRange,
  isAutoReview,
  reviewStepLabel,
} from "../../lib/autoReview";
import { reviewStage, reviewStages } from "../../lib/reviewStages";
import { STAGE_LABELS } from "../../lib/stageLabels";
import {
  agentName,
  selectedStepId,
  type WaveSelection,
} from "../../lib/workflowOverview";
import { SummaryRow } from "../RunUsageEstimate";
import Button from "../../ui/Button";
import {
  selectorLabel,
  stepOutputLabel,
  stepResultLabels,
  toolLabels,
} from "./stepAccess";

/**
 * Read-only details of one stage of the chosen workflow, shown in place on
 * New review: what it reads, which model runs it and what it produces.
 * Changing the stage is the designer's job, so "Edit in designer" is the
 * only way out of setup from here.
 */
export default function StepDetails({
  selection,
  config,
  onEdit,
}: {
  selection: WaveSelection;
  config: PipelineConfig;
  /** Opens this stage in the designer; omitted while setup is busy. */
  onEdit?: (stageId: string) => void;
}) {
  const stepId = selectedStepId(selection);
  const step = stepId
    ? config.steps.find((candidate) => candidate.id === stepId)
    : undefined;
  const details = step
    ? stepFacts(step, config)
    : stageFacts(selection, config);
  if (!details) return null;
  return (
    <section
      aria-label={`${details.title} details`}
      className="review-step-details"
    >
      {details.description && (
        <p className="text-ui-label text-ink-muted">{details.description}</p>
      )}
      <dl className="mt-2 space-y-1.5">
        {details.facts.map(([label, value]) => (
          <SummaryRow key={label} label={label}>
            {value}
          </SummaryRow>
        ))}
      </dl>
      {onEdit && (
        <Button
          size="sm"
          variant="link"
          className="mt-2"
          onClick={() => onEdit(selection)}
        >
          Edit in designer
        </Button>
      )}
    </section>
  );
}

interface Facts {
  title: string;
  description?: string;
  facts: [string, string][];
}

function modelLine(step: StepConfig): string {
  if (step.kind === "analyzer") return "Runs on this computer, no model";
  const providers = step.agents.map(agentName).join(", ");
  const model = step.model?.trim();
  if (providers && model) return `${providers} · ${model}`;
  if (providers) return providers;
  return model ? model : "This review’s model";
}

function stepFacts(step: StepConfig, config: PipelineConfig): Facts {
  const stage = reviewStage(step);
  const results = stepResultLabels(config.steps);
  const reads = step.context.include.map((selector) =>
    selectorLabel(selector, results),
  );
  const tools = toolLabels(step.tools);
  const facts: [string, string][] = [
    ["Model", modelLine(step)],
    [
      "Reads",
      step.kind === "analyzer"
        ? "The document, on this computer"
        : reads.length > 0
          ? reads.join(" · ")
          : "Nothing from the document",
    ],
  ];
  if (tools.length > 0) facts.push(["Tools", tools.join(", ")]);
  facts.push([
    "Produces",
    step.for_each
      ? `${stepOutputLabel(step)}, once per item (up to ${step.for_each.max})`
      : stepOutputLabel(step),
  ]);
  if (step.run_if) facts.push(["Runs", "Only when needed"]);
  return {
    title: reviewStepLabel(step.id, step.label),
    description: stage ? reviewStages[stage].description : undefined,
    facts,
  };
}

function stageFacts(
  selection: WaveSelection,
  config: PipelineConfig,
): Facts | null {
  const adaptive = isAutoReview(config);
  switch (selection) {
    case "extraction":
      return {
        title: STAGE_LABELS.extracting,
        description:
          "Pipeline reads the text, tables and layout on this computer.",
        facts: [["Model", "None"]],
      };
    case "orientation":
      return {
        title: STAGE_LABELS.orienting,
        description: adaptive
          ? "A model maps the document and chooses the specialists for it."
          : "A model maps the document so every reviewer starts from the same overview.",
        facts: [["Produces", "Document overview"]],
      };
    case "auto_adaptive_agents":
      return {
        title: "Subject and method specialists",
        description: `Pipeline chooses ${adaptiveAgentCountLabel(
          adaptiveAgentCount(config),
          adaptiveAgentRange(config),
        )} specialists for each document. Each writes independent comments.`,
        facts: [["Produces", reviewStages["review-comments"].title]],
      };
    case "merge":
      return {
        title: STAGE_LABELS.merging,
        description:
          "When several models run the same step, their responses are combined into one.",
        facts: [
          [
            "Model",
            config.merge.agents.length > 0
              ? config.merge.agents.map(agentName).join(", ")
              : "This review’s model",
          ],
        ],
      };
    default:
      return null;
  }
}
