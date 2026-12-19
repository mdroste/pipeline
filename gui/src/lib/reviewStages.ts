import type { StepConfig } from "./workflowTypes";

export const MAX_REVIEW_GROUPS = 8;
export const reviewStages = {
  "review-comments": {
    title: "Review comments",
    description:
      "Write independent comments with evidence and suggested revisions.",
  },
  "checked-findings": {
    title: "Checked findings",
    description:
      "Check related comments in parallel against the source and combine duplicates.",
  },
  "ranked-findings": {
    title: "Ranked findings",
    description:
      "Prioritize checked findings and publish the report with topics and evidence.",
  },
} as const;
export type ReviewStage = keyof typeof reviewStages;
export function reviewStage(step: StepConfig): ReviewStage | undefined {
  const key = step.output_schema?.["x-pipeline-schema"];
  if (
    typeof key === "string" &&
    Object.prototype.hasOwnProperty.call(reviewStages, key)
  )
    return key as ReviewStage;
  // Existing role templates use the expanded comment contract.
  const properties = step.output_schema?.properties as
    { findings?: { items?: { required?: unknown } } } | undefined;
  const fields = properties?.findings?.items?.required;
  return Array.isArray(fields) &&
    fields.includes("what_would_help") &&
    fields.includes("problem")
    ? "review-comments"
    : undefined;
}

export const reviewModes = {
  compact: {
    stage: "review-comments",
    label: "Whole paper",
    description:
      "Read the compact paper, test the strongest objection to each comment and flag unresolved questions.",
  },
  challenge: {
    stage: "review-comments",
    label: "Independent challenge",
    description:
      "Look for missed objections across the whole paper. Report up to three. Run in parallel to keep this reading independent.",
  },
  sources: {
    stage: "review-comments",
    label: "Source research",
    description:
      "Start with the introduction, conclusions and references. Share short source passages with checking groups. Enable web search for external research.",
  },
  focused: {
    stage: "checked-findings",
    label: "Check every comment",
    description:
      "Start with cited pages and related passages. Check every comment independently in groups.",
  },
  selective: {
    stage: "checked-findings",
    label: "Selective checks",
    description:
      "Check substantive and uncertain claims independently. Pipeline can match minor quoted text repairs locally and sends a sample for review.",
  },
} as const;
export function reviewMode(value: unknown) {
  return typeof value === "string" &&
    Object.prototype.hasOwnProperty.call(reviewModes, value)
    ? reviewModes[value as keyof typeof reviewModes]
    : undefined;
}
