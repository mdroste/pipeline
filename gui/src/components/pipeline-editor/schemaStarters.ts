// The schemas the schema editor starts from or shows in place of a blank one, and
// the keywords it explains.

export const DIALECT_KEYWORDS: [string, string][] = [
  [
    "type",
    "object, array, string, number, integer, boolean, or null; the artifact root must be object",
  ],
  ["properties / required", "object fields; required lists the mandatory ones"],
  ["items", "the element schema of an array"],
  ["enum", "closed set of allowed values"],
  [
    "minItems / maxItems / uniqueItems",
    "array bounds; uniqueItems is enforced by Pipeline, not providers",
  ],
  ["minLength", "minimum string length; enforced by Pipeline, not providers"],
  ["title / description", "documentation shown here and sent to providers"],
  [
    "x-pipeline-schema",
    "root-only reference to review-comments, checked-findings, ranked-findings, findings-v1, findings-v2, or findings-v2-validation",
  ],
  ["x-pipeline-review-mode", "choose how reviewers read or check evidence"],
  [
    "x-pipeline-group-size",
    "target comments per parallel group for checked-findings (1–24)",
  ],
  [
    "x-pipeline-findings-version",
    "root-only: the findings contract version, a non-negative integer",
  ],
  [
    "x-pipeline-findings-taxonomy",
    "root-only: the categories findings may use, as unique non-empty strings",
  ],
  [
    "x-pipeline-validation-ledger",
    "root-only: marks a contract that records a decision for every finding",
  ],
  [
    "x-pipeline-preserve-findings-from",
    "root-only: the response must keep the named step's finding ids, in order",
  ],
  [
    "x-pipeline-editorial-stage",
    "root-only: marks a Deslopify editorial step (candidates-v1, consolidated-v1, or verified-v1); removing it turns the step into a plain structured step",
  ],
];

// UI rendering of crate::output::text_artifact_schema(). Runtime validation
// remains host-owned; keep this preview in lockstep when that contract changes.
export const TEXT_ARTIFACT_SCHEMA = {
  type: "object",
  required: ["content"],
  properties: {
    content: { type: "string" },
  },
};

export const DEFAULT_ORIENTATION_SCHEMA = { type: "object" };
export const STARTER_JSON_SCHEMA = {
  type: "object",
  required: ["result"],
  properties: {
    result: { type: "string" },
  },
};

export function schemaText(schema: Record<string, unknown>): string {
  return JSON.stringify(schema, null, 2);
}
