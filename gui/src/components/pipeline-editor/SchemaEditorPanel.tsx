import Notice from "../../ui/Notice";
import { reviewModes, reviewMode } from "../../lib/reviewStages";
import { workflowSchemaClient } from "../../lib/workflowSchemaClient";
import type { ProviderSchemaPreview } from "../../lib/workflowSchemaClient";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import type { AutoReviewCatalog } from "../../lib/reviewCatalogTypes";
import type { StepConfig } from "../../lib/workflowTypes";
import { AUTO_REVIEW_CONTRACT } from "../../lib/autoReview";
import { ISSUES_SCHEMA } from "./stepTemplates";
import { exampleInstance, outputSchemaError } from "./utils";
import SchemaTreeView from "./SchemaTreeView";
import ReportIssueLink from "../ReportIssueLink";
import Button from "../../ui/Button";
import Select from "../../ui/Select";

const DIALECT_KEYWORDS: [string, string][] = [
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

const DEFAULT_ORIENTATION_SCHEMA = { type: "object" };
const STARTER_JSON_SCHEMA = {
  type: "object",
  required: ["result"],
  properties: {
    result: { type: "string" },
  },
};

export type SchemaEditorTarget =
  | {
      kind: "orientation";
      schema?: Record<string, unknown> | null;
      autoReview: boolean;
    }
  | {
      kind: "step";
      step: StepConfig;
      publishesFindings: boolean;
    };

function schemaText(schema: Record<string, unknown>): string {
  return JSON.stringify(schema, null, 2);
}

export default function SchemaEditorPanel({
  target,
  scopeKey,
  onOrientationSchemaChange,
  onStepSchemaChange,
  onDraftValidityChange,
  onBrowseCatalog,
}: {
  target: SchemaEditorTarget;
  scopeKey: string;
  onOrientationSchemaChange: (schema: Record<string, unknown> | null) => void;
  onStepSchemaChange: (
    id: string,
    schema: Record<string, unknown> | null,
  ) => void;
  onDraftValidityChange: (valid: boolean) => void;
  onBrowseCatalog?: (tab: "subjects" | "methods") => void;
}) {
  const targetKey =
    target.kind === "orientation" ? "orientation" : target.step.id;
  const draftKey = `${scopeKey}:${targetKey}`;
  const configuredSchema =
    target.kind === "orientation"
      ? (target.schema ?? null)
      : (target.step.output_schema ?? null);
  const [draft, setDraft] = useState(
    configuredSchema ? schemaText(configuredSchema) : "",
  );
  const [error, setError] = useState<string | null>(null);
  const [catalog, setCatalog] = useState<AutoReviewCatalog | null>(null);
  const [resolvedSchema, setResolvedSchema] = useState<Record<
    string,
    unknown
  > | null>(null);
  const [resolutionError, setResolutionError] = useState<string | null>(null);
  const [resolving, setResolving] = useState(false);
  const [providerPreview, setProviderPreview] =
    useState<ProviderSchemaPreview | null>(null);
  const [providerPreviewError, setProviderPreviewError] = useState<
    string | null
  >(null);
  const [previewingProvider, setPreviewingProvider] = useState(false);
  const strategyLabel = useId();
  const groupSizeLabel = useId();
  const [referencedSchema, setReferencedSchema] = useState<Record<
    string,
    unknown
  > | null>(null);

  // The schema object this panel last sent to the workflow, or loaded from it.
  // The owner stores that same object, so identity tells this panel's own
  // edits apart from outside changes such as undo, redo or a reset.
  const syncedSchema = useRef<{
    key: string;
    schema: Record<string, unknown> | null;
  } | null>(null);
  // Bumped whenever the draft changes, so a preview or resolution still in
  // flight cannot land on a later draft or another step.
  const draftGeneration = useRef(0);
  const clearDerivedSchemas = () => {
    draftGeneration.current += 1;
    setResolvedSchema(null);
    setResolutionError(null);
    setResolving(false);
    setProviderPreview(null);
    setProviderPreviewError(null);
    setPreviewingProvider(false);
  };
  const emitSchema = (schema: Record<string, unknown> | null) => {
    syncedSchema.current = { key: draftKey, schema };
    if (target.kind === "orientation") {
      onOrientationSchemaChange(schema);
    } else {
      onStepSchemaChange(target.step.id, schema);
    }
  };

  useEffect(() => {
    const synced = syncedSchema.current;
    if (synced?.key === draftKey && synced.schema === configuredSchema) return;
    // A new target, or an outside change to this one, replaces the draft.
    // The panel's own valid edits keep their local formatting and caret.
    syncedSchema.current = { key: draftKey, schema: configuredSchema };
    setDraft(configuredSchema ? schemaText(configuredSchema) : "");
    setError(null);
    clearDerivedSchemas();
    onDraftValidityChange(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [draftKey, configuredSchema]);

  // The current draft as a valid parsed schema, for the structure and example
  // views. An invalid draft hides the example; the textarea stays.
  const parsedDraft = useMemo<Record<string, unknown> | null>(() => {
    if (!draft.trim()) return null;
    try {
      const parsed = JSON.parse(draft) as Record<string, unknown>;
      return outputSchemaError(parsed) ? null : parsed;
    } catch {
      return null;
    }
  }, [draft]);

  const liveReference =
    typeof parsedDraft?.["x-pipeline-schema"] === "string"
      ? (parsedDraft["x-pipeline-schema"] as string)
      : null;

  // A live reference stands in for the whole contract; the backend resolves
  // it, with any taxonomy beside it, so the structure view shows what the step
  // actually promises for every reference it knows.
  useEffect(() => {
    if (!liveReference || !parsedDraft) {
      setReferencedSchema(null);
      return;
    }
    let live = true;
    workflowSchemaClient
      .preview({ schema: parsedDraft })
      .then((preview) => {
        if (live) setReferencedSchema(preview.projected);
      })
      .catch(() => {
        if (live) setReferencedSchema(null);
      });
    return () => {
      live = false;
    };
  }, [liveReference, parsedDraft]);

  const structureSchema = liveReference ? referencedSchema : parsedDraft;

  // While a draft is momentarily invalid, keep showing the last valid
  // structure so the view above the textarea does not collapse mid-typing.
  const [lastStructure, setLastStructure] = useState<{
    key: string;
    schema: Record<string, unknown>;
  } | null>(null);
  useEffect(() => {
    if (structureSchema)
      setLastStructure({ key: draftKey, schema: structureSchema });
  }, [draftKey, structureSchema]);
  const shownStructure =
    structureSchema ??
    (lastStructure?.key === draftKey ? lastStructure.schema : null);

  useEffect(() => () => onDraftValidityChange(true), [onDraftValidityChange]);

  const catalogBacked =
    target.kind === "orientation" && target.autoReview && !!configuredSchema;

  useEffect(() => {
    if (!catalogBacked) {
      setCatalog(null);
      return;
    }
    let live = true;
    workflowSchemaClient
      .catalog()
      .then((value) => {
        if (live) setCatalog(value);
      })
      .catch(() => {
        if (live) setCatalog(null);
      });
    return () => {
      live = false;
    };
  }, [catalogBacked]);

  const applyConfiguredSchema = (schema: Record<string, unknown> | null) => {
    setDraft(schema ? schemaText(schema) : "");
    setError(null);
    clearDerivedSchemas();
    onDraftValidityChange(true);
    emitSchema(schema);
  };

  // The canonical findings contract is served from the binary so the inserted
  // template cannot drift from host validation and the published-findings
  // machinery.
  const insertFindingsSchema = async () => {
    try {
      const schema = await workflowSchemaClient.findings();
      applyConfiguredSchema(schema);
    } catch (caught) {
      setError(caught instanceof Error ? caught.message : String(caught));
      onDraftValidityChange(false);
    }
  };

  const changeDraft = (next: string) => {
    setDraft(next);
    clearDerivedSchemas();
    if (!next.trim()) {
      // Clearing the box is usually the first half of pasting a new schema.
      // Removing the schema takes the explicit button below.
      setError(
        target.kind === "step"
          ? "Paste a schema or choose Return to Markdown output."
          : target.autoReview
            ? "This review requires its generated document overview schema."
            : "Paste a schema or choose Use Pipeline default.",
      );
      onDraftValidityChange(false);
      return;
    }
    try {
      const parsed = JSON.parse(next) as Record<string, unknown>;
      const validationError = outputSchemaError(parsed);
      if (validationError) {
        setError(validationError);
        onDraftValidityChange(false);
        return;
      }
      if (
        target.kind === "step" &&
        (parsed["x-pipeline-contract"] !== undefined ||
          parsed["x-pipeline-adaptive-agent-count"] !== undefined)
      ) {
        setError(
          "x-pipeline contract settings are reserved for the document overview schema.",
        );
        onDraftValidityChange(false);
        return;
      }
      if (
        target.kind === "orientation" &&
        target.autoReview &&
        parsed["x-pipeline-contract"] !== AUTO_REVIEW_CONTRACT
      ) {
        setError(
          `This review must retain x-pipeline-contract: "${AUTO_REVIEW_CONTRACT}". ` +
            "Create a separate custom review to replace this host-owned contract.",
        );
        onDraftValidityChange(false);
        return;
      }
      setError(null);
      onDraftValidityChange(true);
      emitSchema(parsed);
    } catch (parseError) {
      setError(
        parseError instanceof Error ? parseError.message : "invalid JSON",
      );
      onDraftValidityChange(false);
    }
  };

  const toggleProviderPreview = async () => {
    if (providerPreview) {
      setProviderPreview(null);
      return;
    }
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(draft) as Record<string, unknown>;
    } catch {
      setProviderPreviewError(
        "Fix the JSON draft before previewing the provider schema.",
      );
      return;
    }
    const generation = draftGeneration.current;
    setPreviewingProvider(true);
    setProviderPreviewError(null);
    try {
      const preview = await workflowSchemaClient.preview({
        schema: parsed,
      });
      if (draftGeneration.current === generation) setProviderPreview(preview);
    } catch (caught) {
      if (draftGeneration.current === generation) {
        setProviderPreviewError(
          caught instanceof Error ? caught.message : String(caught),
        );
      }
    } finally {
      if (draftGeneration.current === generation) setPreviewingProvider(false);
    }
  };

  const toggleResolvedSchema = async () => {
    if (resolvedSchema) {
      setResolvedSchema(null);
      return;
    }
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(draft) as Record<string, unknown>;
    } catch {
      setResolutionError(
        "Fix the JSON draft before resolving its catalog references.",
      );
      return;
    }
    const generation = draftGeneration.current;
    setResolving(true);
    setResolutionError(null);
    try {
      const resolved = await workflowSchemaClient.resolve({ schema: parsed });
      if (draftGeneration.current === generation) setResolvedSchema(resolved);
    } catch (caught) {
      if (draftGeneration.current === generation) {
        setResolutionError(
          caught instanceof Error ? caught.message : String(caught),
        );
      }
    } finally {
      if (draftGeneration.current === generation) setResolving(false);
    }
  };

  const title =
    target.kind === "orientation"
      ? "Document overview schema"
      : `${target.step.label} output schema`;
  const isManagedText = target.kind === "step" && !configuredSchema;
  const isDefaultOrientation =
    target.kind === "orientation" && !configuredSchema;

  if (target.kind === "step" && target.step.kind === "analyzer") {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="border-b border-line px-5 py-4">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-base font-semibold text-ink">
              {target.step.label} result
            </h2>
            <span className="rounded-full bg-sunken px-2 py-0.5 text-ui-meta font-medium text-ink-muted">
              Pipeline writes this result
            </span>
          </div>
          <p className="mt-1.5 max-w-3xl text-xs leading-relaxed text-ink-muted">
            This check uses a fixed output format and does not call a model.
          </p>
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="border-b border-line px-5 py-4">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-base font-semibold text-ink">{title}</h2>
          <span className="rounded-full bg-sunken px-2 py-0.5 text-ui-meta font-medium text-ink-muted">
            {configuredSchema
              ? target.kind === "orientation" && target.autoReview
                ? "Adaptive contract"
                : "Review contract"
              : target.kind === "orientation"
                ? "Pipeline default"
                : "Managed Markdown"}
          </span>
          {target.kind === "step" && !target.step.enabled && (
            <span className="rounded-full bg-sunken px-2 py-0.5 text-ui-meta text-ink-muted">
              Step disabled
            </span>
          )}
          {target.kind === "step" && target.publishesFindings && (
            <span className="rounded-full bg-sunken px-2 py-0.5 text-ui-meta text-ink-muted">
              Published findings
            </span>
          )}
        </div>
        <p className="mt-1.5 max-w-3xl text-xs leading-relaxed text-ink-muted">
          {isManagedText
            ? "Pipeline constrains the provider response with this envelope, then stores only its content field as the step’s Markdown report."
            : isDefaultOrientation
              ? "Pipeline requires one JSON object. Add a custom schema when the review depends on particular document overview fields."
              : catalogBacked
                ? "Pipeline validates the saved document overview against this contract. Review planning uses a smaller response format containing only the reviewer candidates supplied for that document."
                : liveReference === "ranked-findings"
                  ? "The model orders findings by ID. Pipeline assembles the report from the original checked text and evidence. The preview shows the decisions the model returns."
                  : liveReference === "checked-findings"
                    ? "Pipeline checks related comments in parallel. The preview shows the response for one group."
                    : "Pipeline asks the provider to return this JSON format and checks the response before saving it."}
        </p>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-5">
        {isManagedText || isDefaultOrientation ? (
          <div className="max-w-3xl space-y-5">
            <div>
              <div className="mb-2 flex items-center justify-between gap-3">
                <h3 className="ui-section-label">Effective provider schema</h3>
                <span className="text-ui-meta text-ink-muted">
                  Managed by Pipeline
                </span>
              </div>
              <pre
                aria-label={
                  target.kind === "orientation"
                    ? "Effective document overview schema"
                    : `Effective schema for ${target.step.label}`
                }
                className="overflow-x-auto rounded-xl border border-line bg-sunken p-4 font-mono text-xs leading-relaxed text-ink"
              >
                {schemaText(
                  isManagedText
                    ? TEXT_ARTIFACT_SCHEMA
                    : DEFAULT_ORIENTATION_SCHEMA,
                )}
              </pre>
            </div>

            <div className="rounded-xl border border-line bg-surface p-4">
              <h3 className="text-sm font-medium text-ink">
                {isManagedText
                  ? "Need structured JSON instead?"
                  : "Need a more specific survey contract?"}
              </h3>
              <p className="mt-1 text-xs leading-relaxed text-ink-muted">
                {isManagedText
                  ? "A custom schema saves the step’s result as JSON. Supporting files are saved separately."
                  : "A custom schema can require the exact fields that downstream conditions and prompts rely on."}
              </p>
              <div className="mt-3 flex flex-wrap gap-2">
                <Button
                  size="sm"
                  variant="primary"
                  onClick={() =>
                    applyConfiguredSchema(
                      isManagedText
                        ? STARTER_JSON_SCHEMA
                        : DEFAULT_ORIENTATION_SCHEMA,
                    )
                  }
                >
                  {isManagedText
                    ? "Create custom JSON schema"
                    : "Customize schema"}
                </Button>
                {isManagedText && (
                  <>
                    <Button
                      size="sm"
                      onClick={() => void insertFindingsSchema()}
                    >
                      Use findings schema
                    </Button>
                    <Button
                      size="sm"
                      onClick={() => applyConfiguredSchema(ISSUES_SCHEMA)}
                    >
                      Use legacy issues schema
                    </Button>
                  </>
                )}
              </div>
            </div>
          </div>
        ) : (
          <div className="max-w-4xl space-y-4">
            {catalogBacked && (
              <section className="rounded-ui-md border border-line bg-sunken p-4">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div>
                    <h3 className="text-sm font-medium text-ink">
                      Live specialist catalog
                    </h3>
                    <p className="mt-1 max-w-2xl text-xs leading-relaxed text-ink-muted">
                      Pipeline expands catalog references into allowed values
                      for each model call.
                    </p>
                  </div>
                  <div className="flex flex-wrap gap-2">
                    {onBrowseCatalog && (
                      <Button
                        size="sm"
                        onClick={() => onBrowseCatalog("subjects")}
                      >
                        Browse catalog
                      </Button>
                    )}
                    <Button
                      size="sm"
                      variant="primary"
                      disabled={resolving || !!error}
                      onClick={toggleResolvedSchema}
                    >
                      {resolving
                        ? "Resolving…"
                        : resolvedSchema
                          ? "Hide resolved schema"
                          : "View resolved provider schema"}
                    </Button>
                  </div>
                </div>
                {catalog && (
                  <p className="mt-3 text-ui-meta text-ink-muted">
                    {catalog.subjectCount} subject roles · {catalog.methodCount}{" "}
                    method roles · {catalog.genreCount} document genres ·{" "}
                    <span className="font-mono">
                      {catalog.revision.slice(0, 19)}…
                    </span>
                  </p>
                )}
                {resolutionError && (
                  <p role="alert" className="mt-3 text-xs text-danger">
                    Couldn't resolve catalog references. {resolutionError}
                    <ReportIssueLink />
                  </p>
                )}
              </section>
            )}
            {liveReference && (
              <section className="rounded-xl border border-line bg-sunken p-4">
                <h3 className="text-sm font-medium text-ink">
                  Live contract reference:{" "}
                  <span className="font-mono">{liveReference}</span>
                </h3>
                <p className="mt-1 max-w-2xl text-xs leading-relaxed text-ink-muted">
                  {liveReference === "checked-findings" ||
                  liveReference === "ranked-findings"
                    ? "Keep this reference to use the built-in checks and report assembly. Customize the instructions and inputs in the step editor."
                    : "This step uses Pipeline’s standard output format, updated for each request. The current format appears below. Replace the reference with a full schema to customize it."}
                </p>
                {parsedDraft &&
                  (liveReference === "review-comments" ||
                    liveReference === "checked-findings") && (
                    <div className="mt-4 space-y-2">
                      <div className="flex flex-wrap items-center gap-2 text-ui-label font-medium">
                        <span id={strategyLabel}>Evidence strategy</span>
                        <Select
                          size="sm"
                          labelledBy={strategyLabel}
                          value={String(
                            parsedDraft["x-pipeline-review-mode"] ?? "",
                          )}
                          onChange={(mode) => {
                            const next = { ...parsedDraft };
                            if (mode) next["x-pipeline-review-mode"] = mode;
                            else delete next["x-pipeline-review-mode"];
                            changeDraft(schemaText(next));
                          }}
                          options={[
                            { value: "", label: "Standard" },
                            ...Object.entries(reviewModes)
                              .filter(
                                ([, item]) => item.stage === liveReference,
                              )
                              .map(([key, item]) => ({
                                value: key,
                                label: item.label,
                              })),
                          ]}
                        />
                      </div>
                      <p className="max-w-xl text-xs leading-relaxed text-ink-muted">
                        {reviewMode(parsedDraft["x-pipeline-review-mode"])
                          ?.description ??
                          "Use the selected materials and standard response format."}{" "}
                        Choose the document and tools in the step’s inputs.
                      </p>
                    </div>
                  )}
                {liveReference === "checked-findings" && parsedDraft && (
                  <div className="mt-3 flex flex-wrap items-center gap-x-4 gap-y-2">
                    <div className="flex items-center gap-2 text-ui-label font-medium">
                      <span id={groupSizeLabel}>Target comments per group</span>
                      <Select
                        size="sm"
                        labelledBy={groupSizeLabel}
                        value={String(
                          Number(parsedDraft["x-pipeline-group-size"] ?? 14),
                        )}
                        onChange={(size) =>
                          changeDraft(
                            schemaText({
                              ...parsedDraft,
                              "x-pipeline-group-size": Number(size),
                            }),
                          )
                        }
                        options={Array.from({ length: 24 }, (_, i) => ({
                          value: String(i + 1),
                          label: String(i + 1),
                        }))}
                      />
                    </div>
                    <p className="max-w-md text-xs leading-relaxed text-ink-muted">
                      Smaller groups can finish sooner but may repeat more
                      reads. Your worker limit controls how many groups run at
                      once.
                    </p>
                  </div>
                )}
              </section>
            )}
            {shownStructure && (
              <div>
                <div className="mb-2 flex flex-wrap items-baseline gap-x-2">
                  <h3 className="ui-section-label">Structure</h3>
                  {!structureSchema && (
                    <span className="text-ui-meta text-ink-muted">
                      Showing the last valid version
                    </span>
                  )}
                </div>
                <SchemaTreeView schema={shownStructure} />
              </div>
            )}
            <div className="mb-2 flex flex-wrap items-center justify-between gap-3">
              <div>
                <label
                  htmlFor="artifact-schema-editor"
                  className="text-ui-label font-semibold uppercase tracking-ui-label text-ink-muted"
                >
                  Portable JSON Schema
                </label>
                <p className="mt-1 text-ui-meta text-ink-muted">
                  Fix the schema errors before saving.
                </p>
              </div>
              <div className="flex flex-wrap gap-3">
                {target.kind === "step" && (
                  <button
                    type="button"
                    onClick={() => void insertFindingsSchema()}
                    className="text-ui-label font-medium text-ink-muted underline underline-offset-2 hover:text-ink"
                  >
                    Use findings schema
                  </button>
                )}
                {target.kind === "step" && (
                  <button
                    type="button"
                    onClick={() => applyConfiguredSchema(ISSUES_SCHEMA)}
                    className="text-ui-label font-medium text-ink-muted underline underline-offset-2 hover:text-ink"
                  >
                    Use legacy issues schema
                  </button>
                )}
                {!(target.kind === "orientation" && target.autoReview) && (
                  <button
                    type="button"
                    onClick={() => applyConfiguredSchema(null)}
                    className="text-ui-label font-medium text-ink-muted underline underline-offset-2 hover:text-ink"
                  >
                    {target.kind === "orientation"
                      ? "Use Pipeline default"
                      : "Return to Markdown output"}
                  </button>
                )}
              </div>
            </div>
            <textarea
              id="artifact-schema-editor"
              aria-label={
                target.kind === "orientation"
                  ? "Document overview output JSON schema"
                  : `Output JSON schema for ${target.step.label}`
              }
              value={draft}
              onChange={(event) => changeDraft(event.target.value)}
              spellCheck={false}
              className="min-h-[26rem] w-full resize-y rounded-xl border border-line-control bg-surface p-4 font-mono text-ui-label leading-relaxed text-ink"
            />
            {error ? (
              <p role="alert" className="mt-2 text-xs text-danger">
                Invalid schema: {error}
              </p>
            ) : (
              <p className="mt-2 text-xs text-success">
                Valid portable Pipeline artifact schema.
              </p>
            )}
            {resolvedSchema && (
              <section className="rounded-xl border border-line bg-sunken p-4">
                <div className="mb-2 flex flex-wrap items-center justify-between gap-3">
                  <h3 className="ui-section-label">Resolved provider schema</h3>
                  <span className="text-ui-meta text-ink-muted">
                    Generated for the current catalog
                  </span>
                </div>
                <pre
                  aria-label="Resolved document overview schema"
                  className="max-h-[32rem] overflow-auto rounded-lg bg-surface p-3 font-mono text-xs leading-relaxed text-ink"
                >
                  {schemaText(resolvedSchema)}
                </pre>
              </section>
            )}
            {target.kind === "step" && target.publishesFindings && (
              <Notice tone="warning" className="mt-3">
                This format lets Pipeline save individual findings. Switching to
                Markdown stops this step from adding findings to the Findings
                list.
              </Notice>
            )}

            <section className="rounded-xl border border-line bg-surface p-4">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div>
                  <h3 className="text-sm font-medium text-ink">
                    Provider schema
                  </h3>
                  <p className="mt-1 max-w-2xl text-xs leading-relaxed text-ink-muted">
                    References and catalogs are expanded; Pipeline-only keywords
                    are removed.
                  </p>
                </div>
                <Button
                  size="sm"
                  disabled={previewingProvider || !!error}
                  onClick={() => void toggleProviderPreview()}
                >
                  {previewingProvider
                    ? "Previewing…"
                    : providerPreview
                      ? "Hide provider view"
                      : "View provider schema"}
                </Button>
              </div>
              {providerPreviewError && (
                <p role="alert" className="mt-3 text-xs text-danger">
                  Couldn't build the provider schema. {providerPreviewError}
                  <ReportIssueLink />
                </p>
              )}
              {providerPreview && (
                <div className="mt-3 space-y-3">
                  <div className="flex flex-wrap items-center gap-2 text-ui-meta">
                    <span
                      className={`rounded-full px-2.5 py-1 font-medium ${
                        providerPreview.bytes <= providerPreview.limit
                          ? "bg-success-soft text-success"
                          : "bg-danger-soft text-danger"
                      }`}
                    >
                      {(providerPreview.bytes / 1024).toFixed(1)} KiB of{" "}
                      {Math.round(providerPreview.limit / 1024)} KiB transport
                      budget
                    </span>
                    <span className="rounded-full bg-sunken px-2.5 py-1 text-ink">
                      Anthropic / Gemini: native constraint
                    </span>
                    <span
                      className={`rounded-full px-2.5 py-1 ${
                        providerPreview.openaiStrict
                          ? "bg-sunken text-ink"
                          : "bg-warning-soft text-warning"
                      }`}
                    >
                      {providerPreview.openaiStrict
                        ? "OpenAI: strict decoding"
                        : "OpenAI: advisory + host validation"}
                    </span>
                  </div>
                  <p className="text-ui-meta leading-relaxed text-ink-muted">
                    {providerPreview.openaiStrict
                      ? "Every declared property is required, so OpenAI decodes against the exact schema."
                      : "Optional properties keep OpenAI in advisory json_schema mode; Pipeline still validates the returned artifact."}
                  </p>
                  <pre
                    aria-label="Provider schema preview"
                    className="max-h-[28rem] overflow-auto rounded-lg bg-sunken p-3 font-mono text-xs leading-relaxed text-ink"
                  >
                    {schemaText(providerPreview.projected)}
                  </pre>
                </div>
              )}
            </section>

            {structureSchema && (
              <details className="rounded-xl border border-line bg-surface p-4">
                <summary className="cursor-pointer text-sm font-medium text-ink">
                  Example response
                </summary>
                <p className="mt-1 text-xs leading-relaxed text-ink-muted">
                  An example of the required format. The model supplies the
                  content.
                </p>
                <pre className="mt-2 max-h-[20rem] overflow-auto rounded-lg bg-sunken p-3 font-mono text-xs leading-relaxed text-ink">
                  {JSON.stringify(exampleInstance(structureSchema), null, 2)}
                </pre>
              </details>
            )}

            <details className="rounded-xl border border-line bg-surface p-4">
              <summary className="cursor-pointer text-sm font-medium text-ink">
                Supported schema keywords
              </summary>
              <p className="mt-1 text-xs leading-relaxed text-ink-muted">
                Pipeline supports only schema rules it can check across all
                providers.
              </p>
              <dl className="mt-2 space-y-1.5">
                {DIALECT_KEYWORDS.map(([keyword, note]) => (
                  <div key={keyword} className="flex flex-wrap gap-x-2 text-xs">
                    <dt className="font-mono font-medium text-ink">
                      {keyword}
                    </dt>
                    <dd className="text-ink-muted">{note}</dd>
                  </div>
                ))}
              </dl>
            </details>
          </div>
        )}
      </div>
    </div>
  );
}
