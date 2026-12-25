// The tokens a workflow prompt may use, and the file types a named input takes.
import type { InputSlot } from "./workflowTypes";

// ── Placeholder catalog ─────────────────────────────────────────────

export interface PlaceholderEntry {
  /** Literal token to insert, e.g. "{prior_outputs}" or "{step:technical}". */
  token: string;
  /** Short user-facing description shown in tooltips/chips. */
  description: string;
}

/** Editor surface that determines which placeholders are valid. */
export type PromptContext =
  | { kind: "parallel" } // step.prompt for a Parallel step
  | { kind: "sequential"; otherStepIds: string[] } // step.prompt for a Sequential step
  | { kind: "parallel_template" } // pipeline-level wrapping template
  | { kind: "merge" } // merge.prompt
  | { kind: "orientation"; autoReview?: boolean }; // orientation-map prompt

/** Substituted both in a parallel step's prompt and in its wrapping template. */
const PARALLEL_PLACEHOLDERS: PlaceholderEntry[] = [
  {
    token: "{orientation}",
    description: "Survey / document overview reference block",
  },
  {
    token: "{input_path}",
    description: "Path to the extracted input text",
  },
  {
    token: "{document_bundle}",
    description: "Path to canonical DocumentBundle JSON",
  },
  {
    token: "{paper_type}",
    description:
      "theory / empirical / mixed (paper surveys only; empty otherwise)",
  },
  {
    token: "{figure_hint}",
    description: "Figure/table access instructions",
  },
  {
    token: "{output_format}",
    description: "Output delivery instructions (file write or markers)",
  },
  {
    token: "{paper_path}",
    description: "Alias of {input_path} (legacy)",
  },
];

/** Return the placeholders that the executor will substitute in this context. */
export function placeholdersFor(ctx: PromptContext): PlaceholderEntry[] {
  switch (ctx.kind) {
    case "parallel":
      return [
        ...PARALLEL_PLACEHOLDERS,
        {
          token: "{item}",
          description: "The current item when the step runs once for each item",
        },
      ];
    case "sequential": {
      const base: PlaceholderEntry[] = [
        {
          token: "{orientation}",
          description: "Path to document overview JSON",
        },
        {
          token: "{prior_outputs}",
          description: "Selected upstream reports concatenated",
        },
        {
          token: "{last_output}",
          description: "Most recent selected upstream report",
        },
        {
          token: "{input_path}",
          description: "Path to the extracted input text",
        },
        {
          token: "{document_bundle}",
          description: "Path to canonical DocumentBundle JSON",
        },
        {
          token: "{paper_path}",
          description: "Alias of {input_path} (legacy)",
        },
        {
          token: "{source_path}",
          description: "Path to the original input (PDF, .tex, folder)",
        },
      ];
      const stepRefs: PlaceholderEntry[] = ctx.otherStepIds.map((id) => ({
        token: `{step:${id}}`,
        description: `Output of step "${id}" only`,
      }));
      return [...base, ...stepRefs];
    }
    case "parallel_template":
      return [
        { token: "{step_prompt}", description: "The individual step's prompt" },
        ...PARALLEL_PLACEHOLDERS,
      ];
    case "merge":
      return [
        { token: "{topic}", description: "Step label being merged" },
        {
          token: "{agent_reports}",
          description: "All agent analyses for this step",
        },
      ];
    case "orientation":
      return [
        {
          token: "{input_text}",
          description: "The extracted input text (truncated to 250k chars)",
        },
        {
          token: "{paper_text}",
          description: "Alias of {input_text} (legacy)",
        },
        ...(ctx.autoReview
          ? [
              {
                token: "{subject_catalog}",
                description:
                  "Live subject-specialist catalog (injected at run time)",
              },
              {
                token: "{method_catalog}",
                description:
                  "Live method-specialist catalog (injected at run time)",
              },
              {
                token: "{genre_catalog}",
                description:
                  "Live document-genre catalog (injected at run time)",
              },
            ]
          : []),
      ];
  }
}

/** File types the named-input picker offers: the slot's own, or every document
 *  type a run accepts for a named input. */
export function inputSlotExtensions(slot: InputSlot): string[] {
  return slot.extensions?.length
    ? slot.extensions
    : ["pdf", "tex", "docx", "pptx", "md", "markdown", "txt"];
}
