// Bring N up to date: the fewest scripts to rerun, in an order the project
// itself gives, for the tables and figures that are behind. Nothing here runs
// anything; the plan is shown for review first.

import type { ResearchExecution } from "../workbench/executionTypes";
import { exhibitList } from "./catchup";
import { fileName, isBehind } from "./derive";
import type { MapExhibit, MapScript, ProjectMap } from "./types";

export interface RerunStep {
  script: string;
  /** Why this script is in the plan. */
  reason: string;
  /** Seconds the last finished run took, when there was one. */
  lastSeconds: number | null;
}
export interface RerunPlan {
  exhibits: MapExhibit[];
  steps: RerunStep[];
  /** False when neither a main script nor the files' links give an order. */
  ordered: boolean;
  /** How the order was found, or why it could not be. */
  basis: string;
}

const producers = (exhibit: MapExhibit) => [
  ...new Set(
    exhibit.files.flatMap((file) =>
      file.producers.map((producer) => producer.script),
    ),
  ),
];

function lastSeconds(
  script: string,
  executions: ResearchExecution[],
): number | null {
  const runs = executions
    .filter(
      (run) =>
        run.outcome === "completed" &&
        run.startedAt &&
        run.endedAt &&
        run.command.some((arg) => arg === script || arg.endsWith(`/${script}`)),
    )
    .sort((a, b) => Date.parse(b.startedAt!) - Date.parse(a.startedAt!));
  const run = runs[0];
  if (!run) return null;
  const seconds =
    (Date.parse(run.endedAt!) - Date.parse(run.startedAt!)) / 1000;
  return Number.isFinite(seconds) && seconds >= 0 ? Math.round(seconds) : null;
}

/**
 * Order `scripts` so that a script runs after any other in the plan that
 * writes a file it reads. Null when the links make a loop.
 */
function byLinks(scripts: MapScript[]): MapScript[] | null {
  const writes = new Map(
    scripts.map((script) => [
      script.path,
      new Set(script.writes.map((link) => link.path)),
    ]),
  );
  const needs = new Map(
    scripts.map((script) => [
      script.path,
      scripts
        .filter(
          (other) =>
            other.path !== script.path &&
            script.reads.some((link) => writes.get(other.path)?.has(link.path)),
        )
        .map((other) => other.path),
    ]),
  );
  const done: MapScript[] = [];
  const left = [...scripts];
  while (left.length) {
    const ready = left.findIndex((script) =>
      needs
        .get(script.path)!
        .every((path) => done.some((d) => d.path === path)),
    );
    if (ready < 0) return null;
    done.push(...left.splice(ready, 1));
  }
  return done;
}

export function rerunPlan(
  map: ProjectMap,
  executions: ResearchExecution[] = [],
): RerunPlan | null {
  const behind = map.exhibits.filter(isBehind);
  if (!behind.length) return null;
  const scripts = new Map(map.scripts.map((script) => [script.path, script]));
  const reasons = new Map<string, MapExhibit[]>();
  for (const exhibit of behind)
    for (const script of producers(exhibit))
      if (scripts.has(script))
        reasons.set(script, [...(reasons.get(script) ?? []), exhibit]);
  // A table behind its data, where code writes that data and changed after
  // it, needs that code first.
  const upstream = new Map<string, string>();
  for (const exhibit of behind) {
    for (const [builder, output] of Object.entries(
      exhibit.state.upstream ?? {},
    ))
      if (scripts.has(builder) && !reasons.has(builder))
        upstream.set(builder, output);
    const data = exhibit.state.because;
    if (exhibit.state.state !== "behind_data" || !data) continue;
    for (const script of map.scripts)
      if (
        script.writes.some((link) => link.path === data) &&
        script.changedMs !== null &&
        exhibit.state.becauseMs !== null &&
        script.changedMs > exhibit.state.becauseMs &&
        !reasons.has(script.path)
      )
        upstream.set(script.path, data);
  }
  const chosen = [...reasons.keys(), ...upstream.keys()]
    .map((path) => scripts.get(path)!)
    .filter(Boolean);
  if (!chosen.length)
    return {
      exhibits: behind,
      steps: [],
      ordered: false,
      basis: "No script in the folder writes these files.",
    };
  const mainOrder = chosen.every((s) => s.order !== null)
    ? [...chosen].sort((a, b) => a.order! - b.order!)
    : null;
  const ordered = byLinks(mainOrder ?? chosen);
  const basis = !ordered
    ? "The scripts read each other's files in a loop, so no order can be read from the folder."
    : mainOrder && ordered.every((script, index) => script === mainOrder[index])
      ? `In the order ${fileName(map.roles.mainScript ?? "the main script")} runs them.`
      : chosen.length === 1
        ? "One script."
        : "Each script after any script that writes a file it reads.";
  return {
    exhibits: behind,
    steps: (ordered ?? chosen).map((script) => ({
      script: script.path,
      reason: reasons.has(script.path)
        ? `Writes ${exhibitList(reasons.get(script.path)!)}`
        : `Changed since it last wrote ${fileName(upstream.get(script.path)!)}`,
      lastSeconds: lastSeconds(script.path, executions),
    })),
    ordered: ordered !== null,
    basis,
  };
}

/** `about 2 minutes`, for a step's last run. */
export function duration(seconds: number | null): string {
  if (seconds === null) return "not run here yet";
  if (seconds < 60) return `${seconds} s last time`;
  const minutes = Math.round(seconds / 60);
  return `${minutes} min last time`;
}
