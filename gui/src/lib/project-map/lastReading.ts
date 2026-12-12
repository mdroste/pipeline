// The last reading of each project's folder, kept on this computer. A view
// that opens after the app starts shows it at once and reads the folder behind
// it, as it already does when it opens again within one run of the app.

import type { ProjectChecks, ProjectMap } from "./types";

const PREFIX = "pipeline.project.last-reading.";
/** A reading longer than this is not kept: it would crowd out preferences. */
const MAX_CHARS = 2_000_000;

type Part = "map" | "checks";
interface Stored<T> {
  /** The folder the reading was made of. Another folder starts empty. */
  root: string;
  value: T;
}

const key = (part: Part, workspaceId: string) =>
  `${PREFIX}${part}.${workspaceId}`;

function load(part: Part, workspaceId: string, root: string): unknown {
  try {
    const stored = JSON.parse(
      localStorage.getItem(key(part, workspaceId)) ?? "null",
    ) as Partial<Stored<unknown>> | null;
    return stored?.root === root ? stored.value : null;
  } catch {
    return null;
  }
}

/** The last map and checks read from `root` for this project, if kept. */
export function storedReading(
  workspaceId: string,
  root: string,
): { map: ProjectMap | null; checks: ProjectChecks | null } {
  const map = load("map", workspaceId, root) as ProjectMap | null;
  const checks = load("checks", workspaceId, root) as ProjectChecks | null;
  return {
    map: typeof map?.state === "string" ? map : null,
    checks: Array.isArray(checks?.checks) ? checks : null,
  };
}

/** Keep the map or the checks just read from `root`. */
export function storeReading(
  workspaceId: string,
  root: string,
  reading: { map: ProjectMap } | { checks: ProjectChecks },
) {
  const [part, value] =
    "map" in reading
      ? (["map", reading.map] as const)
      : (["checks", reading.checks] as const);
  let size = Infinity;
  try {
    const text = JSON.stringify({ root, value } satisfies Stored<unknown>);
    size = text.length;
    if (text.length > MAX_CHARS)
      localStorage.removeItem(key(part, workspaceId));
    else localStorage.setItem(key(part, workspaceId), text);
  } catch {
    /* The reading is a convenience; a full or blocked store drops it. */
  }
  return size;
}

/** Forget every kept reading. Tests start from nothing. */
export function forgetStoredReadings() {
  try {
    const names = Array.from({ length: localStorage.length }, (_, at) =>
      localStorage.key(at),
    );
    for (const name of names)
      if (name?.startsWith(PREFIX)) localStorage.removeItem(name);
  } catch {
    /* Nothing was kept. */
  }
}
