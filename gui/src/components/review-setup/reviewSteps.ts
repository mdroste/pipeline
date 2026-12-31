// The steps of a review as Review details lists them, before and after the
// review is prepared. A prepared review adds the models it will call, how many
// calls each step makes and the documents it was given.
import {
  adaptiveAgentCount,
  adaptiveAgentCountLabel,
  adaptiveAgentRange,
  isAutoReview,
  reviewStepLabel,
} from "../../lib/autoReview";
import { isBookkeeping } from "../../lib/analyzers";
import { makesOverview } from "../../lib/callsModel";
import { localModelLabel } from "../../lib/localModels";
import type { RosterEntry } from "../../lib/reviewModelTypes";
import {
  MAX_REVIEW_GROUPS,
  reviewStage,
  reviewStages,
} from "../../lib/reviewStages";
import { STAGE_LABELS } from "../../lib/stageLabels";
import {
  agentName,
  selectedStepId,
  stepSelection,
  type WaveSelection,
} from "../../lib/workflowOverview";
import type { PipelineConfig, StepConfig } from "../../lib/workflowTypes";
import {
  stepOutputLabel,
  stepReads,
  stepResultLabels,
  toolLabels,
} from "./stepAccess";

export interface ReviewStep {
  /** What the diagram and the designer call it. */
  selection: WaveSelection;
  label: string;
  /** Beside the label: how many run, or that it may not run. */
  detail?: string;
  description?: string;
  facts: [label: string, value: string][];
}

/** What a prepared review knows beyond its workflow. */
export interface PreparedSteps {
  roster?: RosterEntry[];
  orientationAgent?: string;
  /** Optional documents were added. */
  attached: boolean;
  /** Additional instructions were written. */
  instructed: boolean;
}

/** "Claude · Opus 5.5", the provider and model of a roster line. */
export function rosterModel(entry: RosterEntry): string {
  return `${agentName(entry.provider)} · ${
    entry.model.mode === "pinned"
      ? localModelLabel(entry.model.model)
      : "Automatic"
  }`;
}

/** Whether every document of a batch runs on the same models. */
export function sameRosters(rosters: (RosterEntry[] | undefined)[]): boolean {
  return new Set(rosters.map((roster) => JSON.stringify(roster))).size <= 1;
}

const OWN_MODEL = "This review’s model";
const ONLY_WHEN_NEEDED = "Only when needed";
const names = (agents: string[]) => agents.map(agentName).join(", ");
const callRange = (low: number, high: number) =>
  low === high ? String(low) : `${low}–${high}`;

/** The models a prepared review gives a stage, or one step of it. */
function rosterModels(
  roster: RosterEntry[] | undefined,
  matches: (entry: RosterEntry) => boolean,
): string {
  return [
    ...new Set(
      (roster ?? [])
        .filter((entry) => entry.stage !== "fallback" && matches(entry))
        .map(rosterModel),
    ),
  ].join(", ");
}

/** Specialists inherit file access from the first reviewer. */
const firstReviewer = (config: PipelineConfig) =>
  config.steps.find(
    (step) =>
      step.enabled && step.phase === "parallel" && step.kind !== "analyzer",
  );

function stepCalls(step: StepConfig): { minimum: number; maximum: number } {
  if (reviewStage(step) === "checked-findings")
    return { minimum: 0, maximum: MAX_REVIEW_GROUPS };
  if (reviewStage(step) === "ranked-findings")
    return { minimum: 0, maximum: 1 };
  const agents = Math.max(step.agents.length, 1);
  return {
    minimum: step.for_each || step.run_if ? 0 : agents,
    maximum: agents * (step.for_each ? Math.max(step.for_each.max, 1) : 1),
  };
}

/** Subject and method specialists: how many, and the calls each makes. */
function specialists(config: PipelineConfig, roster?: RosterEntry[]) {
  const count = adaptiveAgentCount(config);
  const range = adaptiveAgentRange(config);
  const assigned = (roster ?? []).filter((entry) => entry.stage === "adaptive");
  const agents = firstReviewer(config)?.agents ?? [];
  return {
    label: adaptiveAgentCountLabel(count, range),
    minimum: count ?? range.totalMin,
    maximum: count ?? range.totalMax,
    models: rosterModels(assigned, () => true) || names(agents),
    each: Math.max(1, assigned.length || agents.length),
  };
}

/** The model calls a workflow makes for one document, when the host has no
 *  usage estimate for it. */
export function workflowCalls(
  config: PipelineConfig,
  roster?: RosterEntry[],
): [low: number, high: number] {
  const auto = isAutoReview(config);
  let [low, high] = [0, 0];
  const add = (minimum: number, maximum: number) => {
    low += minimum;
    high += maximum;
  };
  for (const step of config.steps) {
    // Pipeline checks run on this computer and make no provider call.
    if (!step.enabled || step.kind === "analyzer") continue;
    const calls = stepCalls(step);
    add(calls.minimum, calls.maximum);
    if (config.merge.enabled && step.agents.length > 1)
      add(
        step.for_each ? 0 : 1,
        step.for_each ? Math.max(step.for_each.max, 1) : 1,
      );
  }
  if (auto) {
    const { minimum, maximum, each } = specialists(config, roster);
    const calls = each + Number(config.merge.enabled && each > 1);
    add(minimum * calls, maximum * calls);
  }
  if (makesOverview(config)) add(1, auto ? 3 : 1);
  return [low, high];
}

const facts = (
  ...entries: [label: string, value: string | false | undefined][]
) =>
  entries.filter((entry): entry is [string, string] =>
    Boolean(entry[1]),
  ) as ReviewStep["facts"];

function modelStep(
  step: StepConfig,
  config: PipelineConfig,
  prepared?: PreparedSteps,
): ReviewStep["facts"] {
  const stage = reviewStage(step);
  const { minimum, maximum } = stepCalls(step);
  const model = step.model?.trim();
  const reads = stepReads(
    step,
    stepResultLabels(config.steps),
    prepared?.attached,
  );
  const readsSpecialists =
    stage === "checked-findings" ||
    (step.id === "auto_synthesis" &&
      !config.steps.some(
        (other) => other.enabled && reviewStage(other) === "checked-findings",
      ));
  if (isAutoReview(config) && readsSpecialists)
    reads.push(`Specialist results (${specialists(config).label})`);
  if (prepared?.instructed) reads.unshift("Additional instructions");
  const output = stepOutputLabel(step);
  return facts(
    [
      "Model",
      rosterModels(prepared?.roster, (entry) =>
        entry.step_ids.includes(step.id),
      ) ||
        [names(step.agents), model].filter(Boolean).join(" · ") ||
        OWN_MODEL,
    ],
    [
      "Calls",
      prepared &&
        (stage === "checked-findings"
          ? `Up to ${maximum} groups at once`
          : maximum > minimum
            ? `Up to ${maximum}`
            : String(minimum)),
    ],
    ["Reads", reads.join(" · ")],
    ["Tools", toolLabels(step.tools).join(", ")],
    [
      "Produces",
      step.for_each && !stage
        ? `${output}, once per item (up to ${step.for_each.max})`
        : output,
    ],
  );
}

function workflowStep(
  step: StepConfig,
  config: PipelineConfig,
  prepared?: PreparedSteps,
): ReviewStep {
  const stage = reviewStage(step);
  const pangram = step.analyzer?.id === "pangram_check";
  return {
    selection: stepSelection(step.id),
    label: reviewStepLabel(step.id, step.label),
    detail: step.run_if ? ONLY_WHEN_NEEDED : undefined,
    description: stage ? reviewStages[stage].description : undefined,
    facts:
      step.kind === "analyzer"
        ? facts(
            [
              "Model",
              pangram
                ? "Pangram, on your account"
                : "Runs on this computer, no model",
            ],
            [
              "Reads",
              pangram ? "The document" : "The document, on this computer",
            ],
            ["Produces", stepOutputLabel(step)],
          )
        : modelStep(step, config, prepared),
  };
}

function planningStep(
  config: PipelineConfig,
  prepared?: PreparedSteps,
): ReviewStep {
  const auto = isAutoReview(config);
  return {
    selection: "orientation",
    label: STAGE_LABELS.orienting,
    description: auto
      ? "A model maps the document and chooses the specialists for it."
      : "A model maps the document so every reviewer starts from the same overview.",
    facts: facts(
      [
        "Model",
        rosterModels(
          prepared?.roster,
          (entry) => entry.stage === "orientation",
        ) ||
          (prepared?.orientationAgent
            ? agentName(prepared.orientationAgent)
            : OWN_MODEL),
      ],
      ["Calls", prepared && (auto ? "1–3" : "1")],
      [
        "Reads",
        [
          prepared?.instructed && "Additional instructions",
          "The document",
          ...(auto
            ? (config.extraction?.extra_inputs ?? []).map(
                (slot) => `Input: ${slot.key}`,
              )
            : []),
        ]
          .filter(Boolean)
          .join(" · "),
      ],
      ["Produces", "Document overview"],
    ),
  };
}

function specialistsStep(
  config: PipelineConfig,
  prepared?: PreparedSteps,
): ReviewStep {
  const { label, models, minimum, maximum, each } = specialists(
    config,
    prepared?.roster,
  );
  const donor = firstReviewer(config);
  const reads = donor
    ? stepReads(donor, stepResultLabels(config.steps), prepared?.attached)
    : [];
  if (prepared?.instructed) reads.unshift("Additional instructions");
  return {
    selection: "auto_adaptive_agents",
    label: "Subject and method specialists",
    detail: `${label} for each document`,
    description: `Pipeline chooses ${label} specialists for each document. Each writes independent comments.`,
    facts: facts(
      ["Model", models || OWN_MODEL],
      ["Calls", prepared && callRange(minimum * each, maximum * each)],
      ["Reads", reads.join(" · ")],
      [
        "Tools",
        toolLabels(
          donor?.tools.filter((tool) => tool === "WebSearch") ?? [],
        ).join(", "),
      ],
      ["Produces", reviewStages["review-comments"].title],
    ),
  };
}

/** Every step in the order it runs. Checks that only prepare or tidy what
 *  other steps use are left out, as in the diagram. */
export function reviewSteps(
  config: PipelineConfig,
  prepared?: PreparedSteps,
): ReviewStep[] {
  const steps = config.steps.filter(
    (step) => step.enabled && !isBookkeeping(step),
  );
  const listed = steps.map((step) => workflowStep(step, config, prepared));
  if (isAutoReview(config)) {
    const editor = steps.findIndex((step) => step.phase === "sequential");
    listed.splice(
      editor < 0 ? listed.length : editor,
      0,
      specialistsStep(config, prepared),
    );
  }
  return makesOverview(config)
    ? [planningStep(config, prepared), ...listed]
    : listed;
}

/** One stage of the diagram, which also draws reading and merging. Its details
 *  sit apart from its name, so they say when it runs. */
export function selectedStep(
  selection: WaveSelection,
  config: PipelineConfig,
): ReviewStep | null {
  const id = selectedStepId(selection);
  const step = id && config.steps.find((candidate) => candidate.id === id);
  if (step) {
    const listed = workflowStep(step, config);
    return listed.detail
      ? { ...listed, facts: [...listed.facts, ["Runs", listed.detail]] }
      : listed;
  }
  switch (selection) {
    case "orientation":
      return planningStep(config);
    case "auto_adaptive_agents":
      return specialistsStep(config);
    case "extraction":
      return {
        selection,
        label: STAGE_LABELS.extracting,
        description:
          "Pipeline reads the text, tables and layout on this computer.",
        facts: [["Model", "None"]],
      };
    case "merge":
      return {
        selection,
        label: STAGE_LABELS.merging,
        description:
          "When several models run the same step, their responses are combined into one.",
        facts: [["Model", names(config.merge.agents) || OWN_MODEL]],
      };
    default:
      return null;
  }
}
