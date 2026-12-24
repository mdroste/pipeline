/**
 * Which model runs which part of one review. New review shows it as a grid:
 * a column per model, a row per stage, and the stage's steps when it is open.
 *
 * A choice for a whole stage is saved on the stage, so it survives a change
 * of workflow. Only steps that differ from their stage are saved one by one.
 * One step never runs two models from the same provider.
 */
import { isAutoReview, reviewStepLabel } from "./autoReview";
import { makesOverview } from "./callsModel";
import { effortOptions, providerTransport } from "./providers";
import { nearestLevel } from "./thinkingLevels";
import type {
  ModelCatalog,
  ModelSelection,
  ReviewModelChoice,
  ReviewStage,
  RosterEntry,
  RunModelOverrides,
} from "./reviewModelTypes";
import type { Settings } from "./settingsTypes";
import type { PipelineConfig } from "./workflowTypes";

/** Calls that are not steps of the workflow (names shared with the backend). */
export const SPECIALISTS = "@specialists";
export const COMBINE = "@combine";
const PLAN = "@plan";

export interface GridStep {
  id: string;
  label: string;
  /** Several models can run this step, each on its own. */
  multi: boolean;
  /** The step makes no call as things stand, so the grid leaves it out. */
  idle?: boolean;
}

export interface GridStage {
  id: ReviewStage;
  label: string;
  steps: GridStep[];
}

/** The review model, then the added ones: the grid's columns. */
export function gridModels(value: RunModelOverrides): ReviewModelChoice[] {
  return value.review
    ? [value.review, ...(value.added_models ?? [])]
    : (value.added_models ?? []);
}

const modelSteps = (config: PipelineConfig, phase: "parallel" | "sequential") =>
  config.steps.filter(
    (step) => step.enabled && step.phase === phase && step.kind !== "analyzer",
  );

/** The stages this workflow has, with the steps in each. */
export function gridStages(
  config: PipelineConfig,
  value: RunModelOverrides,
): GridStage[] {
  const reviewers = modelSteps(config, "parallel").map((step) => ({
    id: step.id,
    label: reviewStepLabel(step.id, step.label || step.id),
    // An editorial stage keeps one editor.
    multi:
      typeof step.output_schema?.["x-pipeline-editorial-stage"] !== "string",
  }));
  if (reviewers.length && isAutoReview(config))
    reviewers.push({
      id: SPECIALISTS,
      label: "Subject and method specialists",
      multi: true,
    });
  const review: GridStage = { id: "review", label: "Review", steps: reviewers };
  const checks: GridStep[] = modelSteps(config, "sequential").map((step) => ({
    id: step.id,
    label: reviewStepLabel(step.id, step.label || step.id),
    multi: false,
  }));
  const label =
    checks.length === 1
      ? checks[0].label
      : reviewers.length
        ? "Check and rank"
        : "Steps";
  if (config.merge.enabled && reviewers.length) {
    const idle = reviewers.every(
      (step) => modelsFor(value, review, step).length < 2,
    );
    checks.unshift({
      id: COMBINE,
      label: "Combine reviewers’ comments",
      multi: false,
      idle,
    });
  }
  const stages: GridStage[] = [
    {
      id: "plan",
      label: "Plan",
      steps: makesOverview(config)
        ? [{ id: PLAN, label: "Planning the review", multi: false }]
        : [],
    },
    review,
    {
      id: "check",
      label: checks.some((step) => step.id === COMBINE && !step.idle)
        ? "Check and rank"
        : label,
      steps: checks,
    },
  ];
  return stages.filter((stage) => stage.steps.length > 0);
}

/** What the grid shows: stages and steps that make a call. */
export function shownStages(stages: GridStage[]): GridStage[] {
  return stages
    .map((stage) => ({
      ...stage,
      steps: stage.steps.filter((step) => !step.idle),
    }))
    .filter((stage) => stage.steps.length > 0);
}

/** The columns that run a step, by position. */
export function modelsFor(
  value: RunModelOverrides,
  stage: Pick<GridStage, "id">,
  step: GridStep,
): number[] {
  const own = value.step_models?.[step.id];
  if (own?.length) return own;
  const shared = value.stage_models?.[stage.id] ?? [0];
  return step.multi ? shared : shared.slice(0, 1);
}

type Assigned = Map<string, number[]>;

const readAll = (value: RunModelOverrides, stages: GridStage[]): Assigned =>
  new Map(
    stages.flatMap((stage) =>
      stage.steps.map((step) => [step.id, modelsFor(value, stage, step)]),
    ),
  );

const same = (left: number[], right: number[]) =>
  left.length === right.length && left.every((item) => right.includes(item));

/** Save each stage's most common choice on the stage, and the rest by step.
 *  An idle step follows its stage unless it already had its own model. */
function save(
  value: RunModelOverrides,
  stages: GridStage[],
  assigned: Assigned,
): RunModelOverrides {
  const stage_models: Partial<Record<ReviewStage, number[]>> = {};
  const step_models: Record<string, number[]> = {};
  for (const stage of stages) {
    const steps = stage.steps
      .filter((step) => !step.idle || value.step_models?.[step.id])
      .map((step) => ({ step, models: assigned.get(step.id) ?? [0] }));
    if (!steps.length) continue;
    const exceptions = (shared: number[]) =>
      steps.filter(
        ({ step, models }) =>
          !same(models, step.multi ? shared : shared.slice(0, 1)),
      );
    const shared = steps
      .map(({ models }) => models)
      .reduce((best, next) =>
        exceptions(next).length < exceptions(best).length ? next : best,
      );
    if (!same(shared, [0])) stage_models[stage.id] = shared;
    for (const { step, models } of exceptions(shared))
      step_models[step.id] = models;
  }
  const { stage_models: _stages, step_models: _steps, ...rest } = value;
  return {
    ...rest,
    ...(Object.keys(stage_models).length ? { stage_models } : {}),
    ...(Object.keys(step_models).length ? { step_models } : {}),
  };
}

/** Add `column` to a step that takes several models, replacing one from the
 *  same provider; a step that takes one model switches to it. */
function assign(
  value: RunModelOverrides,
  step: GridStep,
  models: number[],
  column: number,
): number[] {
  if (!step.multi) return [column];
  const columns = gridModels(value);
  return [
    ...models.filter(
      (item) =>
        item !== column &&
        columns[item]?.provider !== columns[column]?.provider,
    ),
    column,
  ].sort((left, right) => left - right);
}

/** One cell of a step. The last model on a step stays. */
export function toggleStep(
  value: RunModelOverrides,
  stages: GridStage[],
  id: string,
  column: number,
): RunModelOverrides {
  const step = stages.flatMap((stage) => stage.steps).find((s) => s.id === id);
  if (!step) return value;
  const assigned = readAll(value, stages);
  const models = assigned.get(id) ?? [0];
  if (!models.includes(column))
    assigned.set(id, assign(value, step, models, column));
  else if (step.multi && models.length > 1)
    assigned.set(
      id,
      models.filter((item) => item !== column),
    );
  return save(value, stages, assigned);
}

/** One cell of a stage: every step in it takes the model, or lets it go. */
export function toggleStage(
  value: RunModelOverrides,
  stages: GridStage[],
  id: ReviewStage,
  column: number,
): RunModelOverrides {
  const stage = stages.find((item) => item.id === id);
  if (!stage) return value;
  const assigned = readAll(value, stages);
  // Steps that take one model have no "also": they join only when nothing
  // else in the stage can.
  const shared = stage.steps.filter((step) => step.multi);
  const steps = shared.length ? shared : stage.steps;
  const all = steps.every((step) => assigned.get(step.id)?.includes(column));
  for (const step of steps) {
    const models = assigned.get(step.id) ?? [0];
    if (!all) assigned.set(step.id, assign(value, step, models, column));
    else if (step.multi && models.length > 1)
      assigned.set(
        step.id,
        models.filter((item) => item !== column),
      );
  }
  return save(value, stages, assigned);
}

/** A new model also reviews, unless its provider already does. */
export function addModel(
  value: RunModelOverrides,
  stages: GridStage[],
  choice: ReviewModelChoice,
): RunModelOverrides {
  const next = {
    ...value,
    added_models: [...(value.added_models ?? []), choice],
  };
  const columns = gridModels(next);
  const column = columns.length - 1;
  const review = stages.find((stage) => stage.id === "review");
  const free =
    review?.steps.some((step) => step.multi) &&
    review.steps.every((step) =>
      modelsFor(value, review, step).every(
        (item) => columns[item]?.provider !== choice.provider,
      ),
    );
  return free ? toggleStage(next, stages, "review", column) : next;
}

/** Steps only the removed model ran go back to the review model. */
export function removeModel(
  value: RunModelOverrides,
  stages: GridStage[],
  column: number,
): RunModelOverrides {
  const assigned = readAll(value, stages);
  for (const [id, models] of assigned) {
    const left = models
      .filter((item) => item !== column)
      .map((item) => (item > column ? item - 1 : item));
    assigned.set(id, left.length ? left : [0]);
  }
  const added = (value.added_models ?? []).filter(
    (_, index) => index !== column - 1,
  );
  const { added_models: _added, ...rest } = value;
  return save(
    { ...rest, ...(added.length ? { added_models: added } : {}) },
    stages,
    assigned,
  );
}

/** Change one column. Where that puts two models from one provider on a step,
 *  the changed one gives way. */
export function changeModel(
  value: RunModelOverrides,
  stages: GridStage[],
  column: number,
  choice: ReviewModelChoice,
): RunModelOverrides {
  const next =
    column === 0
      ? { ...value, review: choice }
      : {
          ...value,
          added_models: (value.added_models ?? []).map((item, index) =>
            index === column - 1 ? choice : item,
          ),
        };
  const columns = gridModels(next);
  const assigned = readAll(next, stages);
  for (const [id, models] of assigned)
    if (
      models.includes(column) &&
      models.some(
        (item) =>
          item !== column && columns[item]?.provider === choice.provider,
      )
    )
      assigned.set(
        id,
        models.filter((item) => item !== column),
      );
  return save(next, stages, assigned);
}

/** Whether two choices run the same models, however they are saved. */
export function sameModels(
  left: RunModelOverrides,
  right: RunModelOverrides,
): boolean {
  const key = (value: RunModelOverrides) =>
    JSON.stringify([
      gridModels(value).map((item) => [item.provider, item.model, item.effort]),
      ...[value.stage_models, value.step_models].map((map) =>
        Object.entries(map ?? {}).sort(([a], [b]) => a.localeCompare(b)),
      ),
    ]);
  return key(left) === key(right);
}

/** Drop choices for steps this workflow does not have. */
export function fitWorkflow(
  value: RunModelOverrides,
  stages: GridStage[],
): RunModelOverrides {
  const known = new Set([
    COMBINE,
    ...stages.flatMap((stage) => stage.steps.map((step) => step.id)),
  ]);
  const saved = Object.entries(value.step_models ?? {});
  const kept = saved.filter(([id]) => known.has(id));
  if (kept.length === saved.length) return value;
  const { step_models: _steps, ...rest } = value;
  return kept.length
    ? { ...rest, step_models: Object.fromEntries(kept) }
    : rest;
}

// --- Models set elsewhere ---

const filled = (map: Record<string, unknown> | undefined) =>
  Object.keys(map ?? {}).length > 0;

/** Labels of the enabled steps the workflow gives a provider, model, or
 *  thinking level, and whether it names a model for combining. */
export function workflowModelSteps(config: PipelineConfig): string[] {
  const steps = config.steps
    .filter(
      (step) =>
        step.enabled &&
        step.kind !== "analyzer" &&
        (step.agents.length > 0 ||
          !!step.model?.trim() ||
          !!step.effort?.trim() ||
          filled(step.model_overrides) ||
          filled(step.effort_overrides)),
    )
    .map((step) => step.id);
  return config.merge.enabled && config.merge.agents.length
    ? [...steps, COMBINE]
    : steps;
}

/** A model ID, or "" when the connection chooses. */
function modelId(
  selection: ModelSelection | undefined,
  catalog?: ModelCatalog,
): string {
  if (selection?.mode === "pinned") return selection.model;
  if (selection?.mode === "role")
    return (
      catalog?.roles.find((role) => role.id === selection.role)?.model ?? ""
    );
  return "";
}

/** The position of `choice`, adding it as a new column when needed. */
function columnFor(columns: ReviewModelChoice[], choice: ReviewModelChoice) {
  const found = columns.findIndex(
    (item) =>
      item.provider === choice.provider &&
      item.model === choice.model &&
      item.effort === choice.effort,
  );
  return found < 0 ? columns.push(choice) - 1 : found;
}

/** The level a review sends `model` for `effort`, so what is shown is what
 *  runs. A list that hasn't loaded changes nothing. */
const levelFor = (
  catalog: ModelCatalog | undefined,
  model: string,
  effort: string,
) =>
  nearestLevel(
    effortOptions(catalog, model ? { mode: "pinned", model } : undefined, []),
    effort,
  );

/** Copy the models a workflow sets into this review, from the backend's list
 *  of what each step would run on. Steps it leaves alone keep their choice. */
export function adoptWorkflowModels(
  value: RunModelOverrides,
  config: PipelineConfig,
  roster: RosterEntry[],
  catalogs: Record<string, ModelCatalog>,
): RunModelOverrides {
  const columns = gridModels(value);
  const chosen: Assigned = new Map();
  const idsOf = (entry: RosterEntry) =>
    entry.stage === "adaptive"
      ? [SPECIALISTS]
      : entry.stage === "merge"
        ? [COMBINE]
        : entry.step_ids;
  for (const entry of roster) {
    if (entry.source !== "workflow" && entry.source !== "settings") continue;
    const catalog = catalogs[entry.provider];
    const model = modelId(entry.model, catalog);
    const column = columnFor(columns, {
      provider: entry.provider,
      model,
      effort: levelFor(catalog, model, entry.effort),
    });
    for (const id of idsOf(entry))
      chosen.set(id, [...new Set([...(chosen.get(id) ?? []), column])]);
  }
  // Several models on one step can include the review model itself.
  for (const entry of roster)
    if (entry.source === "review")
      for (const id of idsOf(entry))
        if (chosen.has(id)) chosen.set(id, [0, ...chosen.get(id)!]);
  const next = {
    ...value,
    ...(columns.length > 1 ? { added_models: columns.slice(1) } : {}),
    // Mark the choices as the steps' own, so an idle one is kept too.
    step_models: { ...value.step_models, ...Object.fromEntries(chosen) },
  };
  const stages = gridStages(config, next);
  return save(next, stages, readAll(next, stages));
}

/** The stage models saved in Settings, as this review's starting choice. A
 *  stage's model may lack the thinking level it inherits, which only its model
 *  list can say, as only the list knows which model a saved tier means. */
export function settingsModels(
  settings: Settings,
  review: ReviewModelChoice,
  catalogs: Record<string, ModelCatalog> = {},
): Pick<RunModelOverrides, "added_models" | "stage_models" | "step_models"> {
  const columns = [review];
  const column = (
    provider: string,
    models: Record<string, ModelSelection> | undefined,
    efforts: Record<string, string> | undefined,
  ) => {
    const key = `${provider}:${providerTransport(settings, provider)}`;
    const selection = models?.[key] ?? models?.[provider];
    const own = provider === review.provider;
    const catalog = catalogs[provider];
    const model = selection
      ? modelId(selection, catalog)
      : own
        ? review.model
        : "";
    const effort =
      efforts?.[key] || efforts?.[provider] || (own ? review.effort : "");
    // The review's own model at its own level is that model, not another one.
    if (own && model === review.model && effort === review.effort) return 0;
    return columnFor(columns, {
      provider,
      model,
      effort: levelFor(catalog, model, effort),
    });
  };
  const one = (
    agent: string | undefined,
    models: Record<string, ModelSelection> | undefined,
    efforts: Record<string, string> | undefined,
  ) =>
    agent || filled(models) || filled(efforts)
      ? [column(agent || review.provider, models, efforts)]
      : null;
  const plan = one(
    settings.default_orientation_agent,
    settings.default_orientation_model_overrides,
    settings.default_orientation_effort_overrides,
  );
  const reviewers = (
    settings.default_parallel_agents?.length
      ? settings.default_parallel_agents
      : filled(settings.default_parallel_model_overrides) ||
          filled(settings.default_parallel_effort_overrides)
        ? [review.provider]
        : []
  ).map((agent) =>
    column(
      agent,
      settings.default_parallel_model_overrides,
      settings.default_parallel_effort_overrides,
    ),
  );
  const check = one(
    settings.default_sequential_agent,
    settings.default_sequential_model_overrides,
    settings.default_sequential_effort_overrides,
  );
  const combine = one(
    settings.default_merge_agent,
    settings.default_merge_model_overrides,
    settings.default_merge_effort_overrides,
  );
  const stage_models: Partial<Record<ReviewStage, number[]>> = {};
  if (plan && !same(plan, [0])) stage_models.plan = plan;
  if (reviewers.length && !same(reviewers, [0]))
    stage_models.review = [...new Set(reviewers)].sort((a, b) => a - b);
  if (check && !same(check, [0])) stage_models.check = check;
  return {
    ...(columns.length > 1 ? { added_models: columns.slice(1) } : {}),
    ...(filled(stage_models) ? { stage_models } : {}),
    ...(combine && !same(combine, stage_models.check ?? [0])
      ? { step_models: { [COMBINE]: combine } }
      : {}),
  };
}
