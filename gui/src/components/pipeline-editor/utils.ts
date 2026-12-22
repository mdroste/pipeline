import type {
  ArtifactSelector,
  Phase,
  PipelineConfig,
  PrimaryArtifactPart,
  StepConfig,
  StepContext,
} from "../../lib/workflowTypes";
import { AUTO_REVIEW_CONTRACT } from "../../lib/autoReview";
import { reviewStages, reviewMode } from "../../lib/reviewStages";
import { stepDependencies } from "../../lib/pipelineHelpers";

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

const OUTPUT_SCHEMA_TYPES = new Set([
  "object",
  "array",
  "string",
  "number",
  "integer",
  "boolean",
  "null",
]);

/** Deterministic example instance for a portable schema, so users see the
 *  JSON shape the step must return. Enums pick their first value; arrays show
 *  max(minItems, 1) elements (capped at 3); when a schema declares required
 *  properties, only those appear. */
export function exampleInstance(schema: unknown, depth = 0): unknown {
  if (
    depth > 16 ||
    !schema ||
    typeof schema !== "object" ||
    Array.isArray(schema)
  )
    return null;
  const object = schema as Record<string, unknown>;
  if (Array.isArray(object.enum) && object.enum.length) return object.enum[0];
  switch (object.type) {
    case "object": {
      const required = new Set(
        Array.isArray(object.required)
          ? (object.required as unknown[]).filter(
              (key): key is string => typeof key === "string",
            )
          : [],
      );
      const properties =
        object.properties && typeof object.properties === "object"
          ? (object.properties as Record<string, unknown>)
          : {};
      const out: Record<string, unknown> = {};
      for (const [key, child] of Object.entries(properties)) {
        if (required.size === 0 || required.has(key)) {
          out[key] = exampleInstance(child, depth + 1);
        }
      }
      return out;
    }
    case "array": {
      const min = typeof object.minItems === "number" ? object.minItems : 0;
      const count = Math.min(Math.max(min, 1), 3);
      return Array.from({ length: count }, () =>
        object.items !== undefined
          ? exampleInstance(object.items, depth + 1)
          : "…",
      );
    }
    case "string":
      return "…";
    case "integer":
      return 1;
    case "number":
      return 1.5;
    case "boolean":
      return true;
    case "null":
      return null;
    default:
      return {};
  }
}
const OUTPUT_SCHEMA_KEYWORDS = new Set([
  "type",
  "enum",
  "minItems",
  "maxItems",
  "minLength",
  "uniqueItems",
  "title",
  "description",
  "required",
  "properties",
  "items",
  "x-pipeline-contract",
  "x-pipeline-catalog",
  "x-pipeline-catalog-policy",
  "x-pipeline-adaptive-agent-count",
  "x-pipeline-findings-version",
  "x-pipeline-findings-taxonomy",
  "x-pipeline-validation-ledger",
  "x-pipeline-preserve-findings-from",
  "x-pipeline-schema",
  "x-pipeline-editorial-stage",
  "x-pipeline-group-size",
  "x-pipeline-review-mode",
]);
/** Declaude's host-owned editorial stages (`editorial::STAGES` in Rust). */
const EDITORIAL_STAGES = new Set([
  "candidates-v1",
  "consolidated-v1",
  "verified-v1",
  "brief-v2",
  "edits-v2",
  "verified-v2",
]);
const OUTPUT_SCHEMA_REFERENCES = new Set([
  "findings-v1",
  "findings-v2",
  "findings-v2-validation",
  ...Object.keys(reviewStages),
]);
const OUTPUT_SCHEMA_CATALOGS = new Set([
  "auto-review.subjects",
  "auto-review.methods",
  "auto-review.genres",
]);

function schemaTypeMatches(type: unknown, value: unknown): boolean {
  switch (type) {
    case "object":
      return !!value && typeof value === "object" && !Array.isArray(value);
    case "array":
      return Array.isArray(value);
    case "string":
      return typeof value === "string";
    case "number":
      return typeof value === "number" && Number.isFinite(value);
    case "integer":
      return typeof value === "number" && Number.isSafeInteger(value);
    case "boolean":
      return typeof value === "boolean";
    case "null":
      return value === null;
    default:
      return false;
  }
}

export function outputSchemaError(
  schema: unknown,
  path = "$",
  depth = 0,
): string | null {
  if (depth > 32) return `${path}: nesting exceeds 32 levels`;
  if (!schema || typeof schema !== "object" || Array.isArray(schema)) {
    return `${path}: schema must be a JSON object`;
  }
  const object = schema as Record<string, unknown>;
  const unknownKeyword = Object.keys(object).find(
    (key) => !OUTPUT_SCHEMA_KEYWORDS.has(key),
  );
  if (unknownKeyword) {
    return `${path}.${unknownKeyword}: unsupported keyword in Pipeline's portable schema dialect`;
  }
  if (
    object.type !== undefined &&
    (typeof object.type !== "string" || !OUTPUT_SCHEMA_TYPES.has(object.type))
  ) {
    return `${path}.type: unsupported type`;
  }
  if (depth === 0 && object.type !== "object") {
    return `${path}.type: artifact schema root must explicitly be 'object' for all-provider portability`;
  }
  for (const keyword of [
    "title",
    "description",
    "x-pipeline-contract",
    "x-pipeline-catalog",
    "x-pipeline-catalog-policy",
    "x-pipeline-validation-ledger",
    "x-pipeline-preserve-findings-from",
    "x-pipeline-schema",
  ] as const) {
    if (object[keyword] !== undefined && typeof object[keyword] !== "string") {
      return `${path}.${keyword}: expected a string`;
    }
  }
  const editorialStage = object["x-pipeline-editorial-stage"];
  if (
    editorialStage !== undefined &&
    (depth > 0 || !EDITORIAL_STAGES.has(editorialStage as string))
  ) {
    return `${path}: unsupported or nested editorial contract stage`;
  }
  if (
    object["x-pipeline-contract"] !== undefined &&
    object["x-pipeline-contract"] !== AUTO_REVIEW_CONTRACT
  ) {
    return `${path}.x-pipeline-contract: unsupported contract`;
  }
  if (
    object["x-pipeline-catalog"] !== undefined &&
    !OUTPUT_SCHEMA_CATALOGS.has(object["x-pipeline-catalog"] as string)
  ) {
    return `${path}.x-pipeline-catalog: unknown Pipeline catalog`;
  }
  if (
    object["x-pipeline-catalog-policy"] !== undefined &&
    object["x-pipeline-catalog-policy"] !== "live"
  ) {
    return `${path}.x-pipeline-catalog-policy: only 'live' is supported`;
  }
  if (
    object["x-pipeline-schema"] !== undefined &&
    !OUTPUT_SCHEMA_REFERENCES.has(object["x-pipeline-schema"] as string)
  ) {
    return `${path}.x-pipeline-schema: unknown Pipeline schema reference`;
  }
  const reading = object["x-pipeline-review-mode"];
  if (
    reading !== undefined &&
    (depth !== 0 ||
      !reviewMode(reading) ||
      reviewMode(reading)?.stage !== object["x-pipeline-schema"])
  )
    return path + ": invalid review mode for this stage";
  const size = object["x-pipeline-group-size"];
  if (
    size !== undefined &&
    (depth !== 0 ||
      object["x-pipeline-schema"] !== "checked-findings" ||
      typeof size !== "number" ||
      !Number.isInteger(size) ||
      size < 1 ||
      size > 24)
  )
    return `${path}: group size must be 1–24 on checked-findings`;
  if (
    Object.keys(reviewStages).includes(String(object["x-pipeline-schema"])) &&
    Object.keys(object).some(
      (key) =>
        key.startsWith("x-pipeline-") &&
        key !== "x-pipeline-schema" &&
        key !== "x-pipeline-group-size" &&
        key !== "x-pipeline-review-mode",
    )
  )
    return "A review stage cannot combine different schema contracts";
  const findingsVersion = object["x-pipeline-findings-version"];
  if (
    findingsVersion !== undefined &&
    (typeof findingsVersion !== "number" ||
      !Number.isSafeInteger(findingsVersion) ||
      findingsVersion < 0)
  ) {
    return `${path}.x-pipeline-findings-version: expected a non-negative integer`;
  }
  const taxonomy = object["x-pipeline-findings-taxonomy"];
  if (taxonomy !== undefined) {
    if (!Array.isArray(taxonomy)) {
      return `${path}.x-pipeline-findings-taxonomy: expected an array`;
    }
    if (
      taxonomy.length === 0 ||
      taxonomy.some((entry) => typeof entry !== "string" || !entry.trim())
    ) {
      return `${path}.x-pipeline-findings-taxonomy: expected non-empty strings`;
    }
    if (new Set(taxonomy).size !== taxonomy.length) {
      return `${path}.x-pipeline-findings-taxonomy: taxonomy values must be unique`;
    }
  }
  if (
    object["x-pipeline-adaptive-agent-count"] !== undefined &&
    (typeof object["x-pipeline-adaptive-agent-count"] !== "number" ||
      !Number.isSafeInteger(object["x-pipeline-adaptive-agent-count"]) ||
      object["x-pipeline-adaptive-agent-count"] < 0)
  ) {
    return `${path}.x-pipeline-adaptive-agent-count: expected a non-negative integer`;
  }
  if (
    object["x-pipeline-adaptive-agent-count"] !== undefined &&
    object["x-pipeline-contract"] !== AUTO_REVIEW_CONTRACT
  ) {
    return `${path}.x-pipeline-adaptive-agent-count: requires the Auto Review contract`;
  }
  if (
    depth > 0 &&
    (object["x-pipeline-contract"] !== undefined ||
      object["x-pipeline-catalog-policy"] !== undefined ||
      object["x-pipeline-adaptive-agent-count"] !== undefined ||
      object["x-pipeline-findings-version"] !== undefined ||
      object["x-pipeline-findings-taxonomy"] !== undefined ||
      object["x-pipeline-validation-ledger"] !== undefined ||
      object["x-pipeline-preserve-findings-from"] !== undefined ||
      object["x-pipeline-schema"] !== undefined)
  ) {
    return `${path}: contract, policy, adaptive-count, findings, ledger, preserve-findings, and schema-reference settings are root-only`;
  }
  if (object["x-pipeline-schema"] !== undefined) {
    const extra = Object.keys(object).find(
      (key) =>
        !key.startsWith("x-pipeline-") &&
        !["type", "title", "description"].includes(key),
    );
    if (extra) {
      return `${path}.${extra}: a schema reference replaces the whole contract; remove structural keywords or the x-pipeline-schema marker`;
    }
  }
  if (object["x-pipeline-catalog"] !== undefined && object.type !== "string") {
    return `${path}.x-pipeline-catalog: catalog-backed values must have type 'string'`;
  }
  if (object.enum !== undefined) {
    if (!Array.isArray(object.enum) || object.enum.length === 0) {
      return `${path}.enum: expected a non-empty array`;
    }
    const encoded = object.enum.map((value) => JSON.stringify(value));
    if (new Set(encoded).size !== encoded.length) {
      return `${path}.enum: entries must be unique`;
    }
    if (
      object.type !== undefined &&
      object.enum.some((value) => !schemaTypeMatches(object.type, value))
    ) {
      return `${path}.enum: every entry must match the declared type`;
    }
  }
  if (object.required !== undefined) {
    if (
      !Array.isArray(object.required) ||
      object.required.some((key) => typeof key !== "string")
    ) {
      return `${path}.required: expected an array of strings`;
    }
    if (new Set(object.required).size !== object.required.length) {
      return `${path}.required: entries must be unique`;
    }
    if (object.type !== undefined && object.type !== "object") {
      return `${path}.required: only valid for an object schema`;
    }
  }
  if (object.properties !== undefined) {
    if (
      !object.properties ||
      typeof object.properties !== "object" ||
      Array.isArray(object.properties)
    ) {
      return `${path}.properties: expected an object`;
    }
    if (object.type !== undefined && object.type !== "object") {
      return `${path}.properties: only valid for an object schema`;
    }
    for (const [key, child] of Object.entries(object.properties)) {
      const error = outputSchemaError(
        child,
        `${path}.properties.${key}`,
        depth + 1,
      );
      if (error) return error;
    }
  }
  if (object.items !== undefined) {
    if (object.type !== undefined && object.type !== "array") {
      return `${path}.items: only valid for an array schema`;
    }
    const error = outputSchemaError(object.items, `${path}.items`, depth + 1);
    if (error) return error;
  }
  for (const keyword of ["minItems", "maxItems"] as const) {
    const value = object[keyword];
    if (
      value !== undefined &&
      (typeof value !== "number" || !Number.isSafeInteger(value) || value < 0)
    ) {
      return `${path}.${keyword}: expected a non-negative integer`;
    }
    if (
      value !== undefined &&
      object.type !== undefined &&
      object.type !== "array"
    ) {
      return `${path}.${keyword}: only valid for an array schema`;
    }
  }
  if (
    typeof object.minItems === "number" &&
    typeof object.maxItems === "number" &&
    object.minItems > object.maxItems
  ) {
    return `${path}: minItems cannot exceed maxItems`;
  }
  if (object.minLength !== undefined) {
    if (
      typeof object.minLength !== "number" ||
      !Number.isSafeInteger(object.minLength) ||
      object.minLength < 0
    ) {
      return `${path}.minLength: expected a non-negative integer`;
    }
    if (object.type !== undefined && object.type !== "string") {
      return `${path}.minLength: only valid for a string schema`;
    }
  }
  if (object.uniqueItems !== undefined) {
    if (typeof object.uniqueItems !== "boolean") {
      return `${path}.uniqueItems: expected a boolean`;
    }
    if (object.type !== undefined && object.type !== "array") {
      return `${path}.uniqueItems: only valid for an array schema`;
    }
  }
  return null;
}

export function normalizeConfig(config: PipelineConfig): PipelineConfig {
  return {
    ...config,
    // The field remains in the wire format for compatibility with existing
    // profiles, but orientation is now a required workflow stage.
    use_orientation: true,
    steps: (config.steps ?? []).map((step) => ({
      ...step,
      after: step.after ?? [],
      context: step.context ?? { include: [] },
    })),
    merge: config.merge ?? { enabled: true, prompt: "", agents: [] },
    outputs: config.outputs ?? {},
    context_cache: config.context_cache ?? { enabled: false },
    extraction: config.extraction ?? { method: "" },
    orientation_prompt: config.orientation_prompt ?? "",
    orientation_schema: config.orientation_schema ?? null,
    parallel_context_template: config.parallel_context_template ?? "",
    variables: config.variables ?? [],
  };
}
