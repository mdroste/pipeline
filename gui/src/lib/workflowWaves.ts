// The order a workflow's steps run in, as the designer and previews draw it.
import type { StepConfig } from "./workflowTypes";

// ── Wave structure ──────────────────────────────────────────────────
//
// Mirrors executor readiness: explicit `after` edges and selected upstream
// artifacts form the dependency graph. All ready Parallel steps run together;
// when no Parallel step is ready, the first ready Sequential step runs alone.

export interface ParallelWave {
  kind: "parallel";
  /** Steps that will run concurrently (one entry per StepConfig, regardless of agent count). */
  steps: StepConfig[];
  /** True if any step in the wave runs on multiple agents — implies an auto-merge node. */
  hasMultiAgent: boolean;
}

export interface SequentialWave {
  kind: "sequential";
  step: StepConfig;
}

export type Wave = ParallelWave | SequentialWave;

/** Every step this one waits on (mirrors the backend's resolve_dependencies). */
export function stepDependencies(step: StepConfig): string[] {
  return [
    ...(step.after ?? []),
    ...(step.context?.include ?? [])
      .filter((selector) => selector.kind === "step")
      .map((selector) => selector.step),
    ...(step.for_each?.artifact?.step ? [step.for_each.artifact.step] : []),
    ...(step.dependency_policy?.required ?? []),
    ...(step.dependency_policy?.quorum ?? []),
  ];
}

export function computeWaves(
  steps: StepConfig[],
  includeDisabled = false,
): Wave[] {
  const eligible = includeDisabled ? steps : steps.filter((s) => s.enabled);
  const eligibleIds = new Set(eligible.map((step) => step.id));
  const dependencies = eligible.map(
    (step) =>
      new Set(stepDependencies(step).filter((id) => eligibleIds.has(id))),
  );
  const waves: Wave[] = [];
  const done = new Set<string>();
  let remaining = eligible.map((_, index) => index);

  while (remaining.length) {
    const ready = remaining.filter((index) =>
      [...dependencies[index]].every((dependency) => done.has(dependency)),
    );
    if (!ready.length) {
      // Keep invalid/cyclic drafts visible. Backend validation will explain the
      // graph error when the user saves.
      const index = remaining[0];
      const step = eligible[index];
      waves.push(
        step.phase === "parallel"
          ? {
              kind: "parallel",
              steps: [step],
              hasMultiAgent: (step.agents?.length ?? 0) > 1,
            }
          : { kind: "sequential", step },
      );
      done.add(step.id);
      remaining = remaining.filter((candidate) => candidate !== index);
      continue;
    }

    const readyParallel = ready.filter(
      (index) => eligible[index].phase === "parallel",
    );
    if (readyParallel.length) {
      const waveSteps = readyParallel.map((index) => eligible[index]);
      waves.push({
        kind: "parallel",
        steps: waveSteps,
        hasMultiAgent: waveSteps.some((step) => (step.agents?.length ?? 0) > 1),
      });
      waveSteps.forEach((step) => done.add(step.id));
      remaining = remaining.filter((index) => !readyParallel.includes(index));
      continue;
    }

    const index = ready[0];
    const step = eligible[index];
    waves.push({
      kind: "sequential",
      step,
    });
    done.add(step.id);
    remaining = remaining.filter((candidate) => candidate !== index);
  }

  return waves;
}
