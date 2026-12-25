// What a step reads: the steps upstream of it, and the inputs a new step starts
// with.
import type {
  ArtifactSelector,
  Phase,
  PrimaryArtifactPart,
  StepConfig,
  StepContext,
} from "../../lib/workflowTypes";
import { stepDependencies } from "../../lib/workflowWaves";

/** Mirror the backend's effective graph and return transitive upstreams. */
export function conditionUpstreamIds(
  steps: StepConfig[],
  targetId: string,
): string[] {
  const enabled = steps.filter((step) => step.enabled);
  const ids = new Set(enabled.map((step) => step.id));
  const dependencies = new Map<string, string[]>();
  for (const step of enabled) {
    dependencies.set(
      step.id,
      [...new Set(stepDependencies(step))].filter((id) => ids.has(id)),
    );
  }
  const upstream = new Set<string>();
  const pending = [...(dependencies.get(targetId) ?? [])];
  while (pending.length) {
    const id = pending.pop()!;
    if (upstream.has(id)) continue;
    upstream.add(id);
    pending.push(...(dependencies.get(id) ?? []));
  }
  return enabled.filter((step) => upstream.has(step.id)).map((step) => step.id);
}

export function primaryPartsForMode(inputMode: string): PrimaryArtifactPart[] {
  if (inputMode === "none") return [];
  if (inputMode === "folder") return ["text", "source"];
  return ["text", "structure", "visuals", "source"];
}

export function defaultStepContext(
  phase: Phase,
  inputMode: string,
  useOrientation: boolean,
  priorSteps: Array<Pick<StepConfig, "id" | "enabled">>,
): StepContext {
  const include: ArtifactSelector[] = [];
  const primary = primaryPartsForMode(inputMode);
  if (phase === "parallel" && primary.length) {
    include.push({ kind: "primary", parts: primary });
  }
  if (useOrientation) include.push({ kind: "survey" });
  if (phase === "sequential") {
    include.push(
      ...priorSteps
        .filter((step) => step.enabled)
        .map((step): ArtifactSelector => ({
          kind: "step",
          step: step.id,
          parts: ["report"],
        })),
    );
  }
  return { include };
}
