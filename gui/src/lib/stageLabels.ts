// The one set of names for a review's stages. The sidebar run list, the step
// list, the Now view and Preview all ask here, so a stage reads the same on
// every surface. The executor's own stage labels ("Parallel agent wave",
// "Merge parallel wave 1") describe scheduling and never reach the screen.

export type ReviewStageKind =
  | "extracting"
  | "orienting"
  | "dispatching"
  | "merging"
  | "synthesizing"
  | "done";

export const STAGE_LABELS: Record<ReviewStageKind, string> = {
  extracting: "Reading the document",
  orienting: "Planning the review",
  dispatching: "Independent reviewers",
  merging: "Combining reviewers’ comments",
  synthesizing: "Checking and ranking findings",
  done: "Report ready",
};

/**
 * Fixed names the backend gives its own preparation calls. They are saved in
 * prepared plans and logs, so the screen renames them here instead.
 */
const PREPARATION_LABELS: Record<string, string> = {
  "Document bundle preparation": STAGE_LABELS.orienting,
  "Input processing": STAGE_LABELS.extracting,
};

/** A backend preparation label as researchers read it; others pass through. */
export function preparationLabel(label: string): string {
  return PREPARATION_LABELS[label] ?? label;
}

/** The fixed backend note about the faster planning effort, renamed. */
export function preparationNote(note: string): string {
  return note.replace(
    /document bundle preparation/gi,
    STAGE_LABELS.orienting.toLowerCase(),
  );
}

/** What the extracting stage reads, recognized from the executor's label. */
function extractingLabel(executorLabel?: string | null): string {
  if (executorLabel && /source.?tree|inventory/i.test(executorLabel))
    return "Reading the source files";
  if (
    executorLabel &&
    /workflow context|review context|prepare run/i.test(executorLabel)
  )
    return "Gathering the review inputs";
  return STAGE_LABELS.extracting;
}

/** Parallel stages whose workflow doesn't use reviewers, by step ID prefix. */
const PARALLEL_STAGES = [
  { prefix: "declaude_edit_", label: "Edit the prose" },
  { prefix: "declaude_referee_", label: "Edit the prose" },
  { prefix: "declaude_find_", label: "Read" },
] as const;

/** The prefix a parallel stage takes its name from. Neighboring stages with the
 *  same one do one job, so the step list gives them one row. */
export function sharedPrefix(
  kind: string | null | undefined,
  stepIds: readonly string[] = [],
): string | undefined {
  if (kind !== "dispatching" || !stepIds.length) return undefined;
  return PARALLEL_STAGES.find(({ prefix }) =>
    stepIds.every((id) => id.startsWith(prefix)),
  )?.prefix;
}

/**
 * The researcher-facing name of one stage. A stage with a single step takes
 * that step's own name. With several, parallel ones are independent reviewers
 * unless the workflow does other work there, and synthesizing ones check and
 * rank the reviewers' findings. `executorLabel` only tells which input the
 * extracting stage reads; it is never shown.
 */
export function stageLabel(
  kind: string | null | undefined,
  options: {
    stepIds?: string[];
    stepLabels?: string[];
    executorLabel?: string | null;
  } = {},
): string {
  if (kind === "extracting") return extractingLabel(options.executorLabel);
  const prefix = sharedPrefix(kind, options.stepIds);
  const named = PARALLEL_STAGES.find((stage) => stage.prefix === prefix);
  if (named) return named.label;
  if (
    (kind === "synthesizing" || kind === "dispatching") &&
    options.stepLabels?.length === 1 &&
    options.stepLabels[0]
  )
    return options.stepLabels[0];
  return STAGE_LABELS[kind as ReviewStageKind] ?? "Starting";
}
