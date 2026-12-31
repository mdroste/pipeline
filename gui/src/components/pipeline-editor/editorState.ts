import { isAutoReview } from "../../lib/autoReview";
import { stepDependencies } from "../../lib/workflowWaves";
import { workflowSchemaClient } from "../../lib/workflowSchemaClient";
import { STAGE_SELECTIONS } from "../../lib/workflowOverview";
import type {
  PipelineConfig,
  StepConfig,
  ArtifactSelector,
  DependencyPolicy,
  ExtractionConfig,
  OutputConfig,
} from "../../lib/workflowTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
export const DEFAULT_EXTRACTION: ExtractionConfig = { method: "" };
const PRESERVE_FINDINGS_KEY = "x-pipeline-preserve-findings-from";
/** The save validator's limit. Labels may be longer, so ids are cut to fit. */
export const MAX_STEP_ID_CHARS = 64;
export const MAX_STEP_LABEL_CHARS = 200;

/**
 * `base`, shortened to the id limit and numbered when already in use or
 * `reserved` (see {@link reservedStepIds}).
 */
export function uniqueStepId(
  base: string,
  steps: StepConfig[],
  reserved: Iterable<string> = [],
) {
  const fitted = (suffix: string) => {
    const room = MAX_STEP_ID_CHARS - suffix.length;
    return base.length > room
      ? `${base.slice(0, room).replace(/_+$/, "")}${suffix}`
      : `${base}${suffix}`;
  };
  // A pseudo-stage's id would hide the step's editor behind the stage's.
  const taken = new Set([
    ...STAGE_SELECTIONS,
    ...reserved,
    ...steps.map((step) => step.id),
  ]);
  let id = fitted("");
  for (let number = 2; taken.has(id); number += 1) id = fitted(`_${number}`);
  return id;
}

/**
 * Ids a new step may not take in this workflow. Auto Review adds its subject
 * and method specialists as steps under their catalog ids, and refuses to run
 * a workflow that already has a step with one of them.
 */
export async function reservedStepIds(
  config: PipelineConfig,
): Promise<string[]> {
  if (!isAutoReview(config)) return [];
  let catalog;
  try {
    catalog = await workflowSchemaClient.catalog();
  } catch (error) {
    throw new Error(
      `The Auto Review specialist list did not load. Pipeline needs it to give the step an ID that no specialist uses. ${workbenchErrorMessage(
        error,
      )}`,
    );
  }
  return [...catalog.disciplines, ...catalog.methodFamilies].flatMap((group) =>
    group.roles.map((role) => role.id),
  );
}

export function prepareExtractionChange(
  config: PipelineConfig,
  patch: Partial<ExtractionConfig>,
) {
  const previous = config.extraction ?? DEFAULT_EXTRACTION;
  const extraction = { ...previous, ...patch };
  const previousInputs = previous.extra_inputs ?? [];
  const nextInputs = extraction.extra_inputs ?? [];
  const renamedInputs = new Map<string, string>();
  if (previousInputs.length === nextInputs.length) {
    const count = (slots: typeof previousInputs, key: string) =>
      slots.filter((slot) => slot.key === key).length;
    previousInputs.forEach((slot, index) => {
      const nextKey = nextInputs[index]?.key;
      // A rename moves selectors only when both keys name exactly one slot.
      // Otherwise the selectors may belong to another slot with that key.
      if (
        nextKey !== undefined &&
        slot.key !== nextKey &&
        count(previousInputs, slot.key) === 1 &&
        count(nextInputs, nextKey) === 1 &&
        count(previousInputs, nextKey) === 0
      ) {
        renamedInputs.set(slot.key, nextKey);
      }
    });
  }
  const namedKeys = new Set(
    (extraction.extra_inputs ?? []).map((slot) => slot.key),
  );
  // Steps that can no longer read something they read now.
  let affectedSteps = 0;
  const steps = config.steps.map((step) => {
    const kept = step.context.include
      .map((selector): ArtifactSelector => {
        if (
          selector.kind === "named_input" &&
          renamedInputs.has(selector.key)
        ) {
          return { ...selector, key: renamedInputs.get(selector.key)! };
        }
        return selector;
      })
      .filter(
        (selector) =>
          !(selector.kind === "primary" && extraction.input_mode === "none") &&
          !(selector.kind === "named_input" && !namedKeys.has(selector.key)),
      );
    if (kept.length < step.context.include.length) affectedSteps += 1;
    return { ...step, context: { ...step.context, include: kept } };
  });
  return { config: { ...config, extraction, steps }, affectedSteps };
}

export function referencingSteps(config: PipelineConfig, id: string) {
  return config.steps.filter(
    (step) =>
      stepDependencies(step).includes(id) ||
      (step.run_if?.kind === "output_matches" && step.run_if.step === id) ||
      step.output_schema?.[PRESERVE_FINDINGS_KEY] === id,
  );
}
/**
 * Steps that repeat over this step's results. Without that source the fan-out
 * has no items and its prompt no `{item}`, so the researcher chooses another
 * source rather than the editor quietly turning it into a single run.
 */
export function fanOutSteps(steps: StepConfig[], id: string) {
  return steps.filter((step) => step.for_each?.artifact?.step === id);
}
export function namedOutputs(config: PipelineConfig, id: string) {
  return (config.outputs?.named ?? []).filter((product) => product.step === id);
}
function withoutPolicyReference(
  policy: DependencyPolicy,
  id: string,
): DependencyPolicy {
  const quorum = (policy.quorum ?? []).filter((member) => member !== id);
  return {
    required: (policy.required ?? []).filter((member) => member !== id),
    quorum,
    minimum_successes: Math.min(policy.minimum_successes ?? 0, quorum.length),
  };
}
export function withoutStepReferences(
  step: StepConfig,
  id: string,
): StepConfig {
  const { [PRESERVE_FINDINGS_KEY]: preserved, ...schema } =
    step.output_schema ?? {};
  return {
    ...step,
    after: (step.after ?? []).filter((dependency) => dependency !== id),
    ...(step.dependency_policy && {
      dependency_policy: withoutPolicyReference(step.dependency_policy, id),
    }),
    context: {
      ...step.context,
      include: step.context.include.filter(
        (selector) => selector.kind !== "step" || selector.step !== id,
      ),
    },
    run_if:
      step.run_if?.kind === "output_matches" && step.run_if.step === id
        ? null
        : step.run_if,
    ...(preserved === id && { output_schema: schema }),
  };
}
export function withoutStepOutputs(
  outputs: OutputConfig | undefined,
  id: string,
): OutputConfig {
  return {
    ...(outputs ?? {}),
    primary_step: outputs?.primary_step === id ? "" : outputs?.primary_step,
    findings_step: outputs?.findings_step === id ? "" : outputs?.findings_step,
    ...(outputs?.named && {
      named: outputs.named.filter((product) => product.step !== id),
    }),
  };
}
