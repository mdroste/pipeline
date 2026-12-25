// Warnings the workflow designer shows before anything runs. They are advice:
// saving is still checked by the native side.
import { placeholdersFor, type PromptContext } from "./workflowPlaceholders";
import type { PipelineConfig } from "./workflowTypes";

// ── Linting ─────────────────────────────────────────────────────────

const PLACEHOLDER_RE = /\{([a-zA-Z][a-zA-Z0-9_]*(?::[a-zA-Z0-9_./-]+)?)\}/g;
// A brace group that is a TeX argument: after a command (\frac{, \cite*{),
// after another group or optional argument (\frac{a}{b}, \cite[p. 3]{k}),
// or as a script (x^{n}, x_{i}).
const TEX_ARGUMENT_BEFORE = /(?:\\[A-Za-z]+\*?[ \t]*|[}\]^_])$/;

export interface LintHit {
  match: string; // The full "{...}" token as it appears.
  index: number; // Character offset in the source text.
  line: number; // 1-based line number of the match.
}

/**
 * Find placeholder-shaped tokens that won't be substituted in the given context.
 *
 * We're deliberately permissive: the regex only flags `{name}` or `{name:value}`
 * tokens that look intentional. Unrelated curly-brace content (LaTeX, JSON
 * snippets, etc.) is preserved as-is by the executor and doesn't need warning.
 */
export function findUnknownPlaceholders(
  text: string,
  ctx: PromptContext,
): LintHit[] {
  const valid = new Set(placeholdersFor(ctx).map((p) => p.token));
  // Backward-compatible aliases the executor still accepts:
  if (ctx.kind === "sequential") {
    valid.add("{referee_reports}");
    valid.add("{editor_synthesis}");
  }
  if (ctx.kind === "parallel_template") valid.add("{item}");
  // Run values reach step prompts and the wrapping template. Merge and
  // orientation prompts have their own short lists and leave them unchanged.
  const takesRunValues = [
    "parallel",
    "sequential",
    "parallel_template",
  ].includes(ctx.kind);
  const hits: LintHit[] = [];
  let line = 1;
  let counted = 0;
  for (const m of text.matchAll(PLACEHOLDER_RE)) {
    const token = m[0];
    if (valid.has(token)) continue;
    const idx = m.index ?? 0;
    if (TEX_ARGUMENT_BEFORE.test(text.slice(Math.max(0, idx - 32), idx)))
      continue;
    // For sequential, accept any {step:<id>} even if id isn't currently present —
    // the user might be drafting before the referenced step exists. We only flag
    // it if it doesn't look like a known token shape at all.
    if (ctx.kind === "sequential" && token.startsWith("{step:")) continue;
    if (
      takesRunValues &&
      (token.startsWith("{var:") || token.startsWith("{input:"))
    )
      continue;
    // Count newlines once across the whole text, not again for every hit.
    for (let at = counted; at < idx; at++) if (text[at] === "\n") line++;
    counted = idx;
    hits.push({ match: token, index: idx, line });
  }
  return hits;
}

// ── Cross-step interface lint ───────────────────────────────────────
//
// Schemas make step interfaces checkable: `{step:<id>}` tokens, run_if
// references, and survey_path pointers can all be verified against the
// workflow's declared contracts before any model runs. These are advisory
// warnings — save-time validation stays with the backend.

export interface WorkflowLintWarning {
  stepId: string;
  field: "prompt" | "condition" | "iteration";
  message: string;
}

/** Walk an RFC 6901 pointer through a portable schema's declared structure.
 *  Returns false only when the schema declares properties that provably do
 *  not contain the pointer's next segment; unknown/open shapes pass. */
function pointerResolvesInSchema(pointer: string, schema: unknown): boolean {
  if (!pointer.startsWith("/")) return false;
  let current = schema;
  for (const raw of pointer.slice(1).split("/")) {
    if (!current || typeof current !== "object" || Array.isArray(current))
      return true;
    const node = current as Record<string, unknown>;
    // A catalog/live reference or an open object cannot be checked further.
    if (node["x-pipeline-schema"] !== undefined) return true;
    const segment = raw.replace(/~1/g, "/").replace(/~0/g, "~");
    if (node.type === "array" || node.items !== undefined) {
      if (!/^\d+$/.test(segment) && segment !== "-") return false;
      current = node.items;
      continue;
    }
    const properties = node.properties;
    if (
      !properties ||
      typeof properties !== "object" ||
      Array.isArray(properties)
    )
      return true;
    const child = (properties as Record<string, unknown>)[segment];
    if (child === undefined) return false;
    current = child;
  }
  return true;
}

/** The text scan the host adds to a planner's notes once the model has
 *  answered (`analyzers::prose::Scan` in Rust, added by `attach_scan`). */
const PROSE_SCAN_SCHEMA = {
  type: "object",
  properties: {
    present: { type: "array", items: { type: "string" } },
    parts: { type: "array" },
    leads: { type: "array" },
  },
};

/** The notes a run condition reads: what the model returns, plus anything the
 *  host adds. The saved format declares only the model's share. */
function surveyNotesSchema(
  schema: Record<string, unknown>,
): Record<string, unknown> {
  const properties = schema.properties;
  if (
    schema["x-pipeline-editorial-stage"] !== "brief-v2" ||
    !properties ||
    typeof properties !== "object"
  )
    return schema;
  return {
    ...schema,
    properties: { ...properties, prose_scan: PROSE_SCAN_SCHEMA },
  };
}

export function lintCrossStepReferences(
  config: PipelineConfig,
): WorkflowLintWarning[] {
  const warnings: WorkflowLintWarning[] = [];
  const ids = new Set(config.steps.map((step) => step.id));
  const enabled = new Set(
    config.steps.filter((step) => step.enabled).map((step) => step.id),
  );
  const withSchema = new Set(
    config.steps.filter((step) => !!step.output_schema).map((step) => step.id),
  );
  // Analyzer checks always return a structured artifact.
  const structuredSources = new Set(
    config.steps
      .filter((step) => !!step.output_schema || step.kind === "analyzer")
      .map((step) => step.id),
  );

  for (const step of config.steps.filter((step) => step.enabled)) {
    for (const match of step.prompt.matchAll(/\{step:([^}]*)\}/g)) {
      const reference = match[1].trim();
      const id = reference.split("#")[0].trim();
      if (!id) {
        warnings.push({
          stepId: step.id,
          message: "prompt contains an empty {step:} reference",
          field: "prompt",
        });
      } else if (!ids.has(id)) {
        warnings.push({
          stepId: step.id,
          message: `prompt references unknown step '{step:${id}}'`,
          field: "prompt",
        });
      } else if (!enabled.has(id)) {
        warnings.push({
          stepId: step.id,
          message: `prompt references disabled step '{step:${id}}'`,
          field: "prompt",
        });
      }
      const pointer = reference.includes("#")
        ? reference.split("#")[1].trim()
        : null;
      if (pointer && !pointer.startsWith("/")) {
        warnings.push({
          stepId: step.id,
          message: `Start the result path in '{step:${reference}}' with '/'.`,
          field: "prompt",
        });
      }
    }
    const condition = step.run_if;
    if (condition?.kind === "output_matches") {
      if (!ids.has(condition.step)) {
        warnings.push({
          stepId: step.id,
          message: `The run condition refers to a missing step, '${condition.step}'.`,
          field: "condition",
        });
      } else if (!enabled.has(condition.step)) {
        warnings.push({
          stepId: step.id,
          message: `The run condition refers to a disabled step, '${condition.step}'.`,
          field: "condition",
        });
      } else if (withSchema.has(condition.step)) {
        warnings.push({
          stepId: step.id,
          message: `This condition reads JSON from '${condition.step}'. Match the text as it appears in that result.`,
          field: "condition",
        });
      }
    }
    if (condition?.kind === "survey_path" && config.orientation_schema) {
      if (
        !pointerResolvesInSchema(
          condition.pointer,
          surveyNotesSchema(config.orientation_schema),
        )
      ) {
        warnings.push({
          stepId: step.id,
          message: `The run condition uses '${condition.pointer}', which is missing from the document overview format.`,
          field: "condition",
        });
      }
    }
    const artifact = step.for_each?.artifact;
    if (
      artifact &&
      ids.has(artifact.step) &&
      !structuredSources.has(artifact.step)
    ) {
      warnings.push({
        stepId: step.id,
        message: `Cannot repeat over items from '${artifact.step}': it returns Markdown. Choose a result with a list of items.`,
        field: "iteration",
      });
    }
  }
  return warnings;
}
