import { reviewModes, reviewMode } from "../../lib/reviewStages";
import { workflowSchemaClient } from "../../lib/workflowSchemaClient";
import type { ProviderSchemaPreview } from "../../lib/workflowSchemaClient";
import { useEffect, useId, useMemo, useRef, useState } from "react";
import type { AutoReviewCatalog } from "../../lib/reviewCatalogTypes";
import type { StepConfig } from "../../lib/workflowTypes";
import { AUTO_REVIEW_CONTRACT } from "../../lib/autoReview";
import { ISSUES_SCHEMA } from "./stepTemplates";
import { exampleInstance, outputSchemaError } from "./outputSchema";
import {
  DIALECT_KEYWORDS,
  TEXT_ARTIFACT_SCHEMA,
  DEFAULT_ORIENTATION_SCHEMA,
  STARTER_JSON_SCHEMA,
  schemaText,
} from "./schemaStarters";
import SchemaTreeView from "./SchemaTreeView";
import Button from "../../ui/Button";
import { Fact, Facts } from "../../ui/Facts";
import Fold from "../../ui/Fold";
import Notice from "../../ui/Notice";
import SectionHeading from "../../ui/SectionHeading";
import Select from "../../ui/Select";
import Tag from "../../ui/Tag";
import { plural } from "../../lib/format";
import { workbenchErrorMessage } from "../../lib/workbenchError";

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
  const errorId = useId();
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
    // oxlint-disable-next-line react-hooks/exhaustive-deps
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
      setError(workbenchErrorMessage(caught));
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
            ? "This workflow requires its generated document overview schema."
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
          `This workflow must keep x-pipeline-contract: "${AUTO_REVIEW_CONTRACT}". ` +
            "Create a separate custom workflow to replace the format Pipeline requires.",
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
        setProviderPreviewError(workbenchErrorMessage(caught));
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
        setResolutionError(workbenchErrorMessage(caught));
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
  // Only what the format itself does not show.
  const description = isManagedText
    ? "Pipeline saves only the content field, as the step’s Markdown report."
    : catalogBacked
      ? "Pipeline checks the saved overview against this format. Review planning uses a smaller one with only that document’s candidate reviewers."
      : liveReference === "ranked-findings"
        ? "The model returns only the order of the findings. Pipeline builds the report from the checked text and evidence."
        : liveReference === "checked-findings"
          ? "The preview shows the response for one group of related comments."
          : null;

  if (target.kind === "step" && target.step.kind === "analyzer") {
    return (
      <div className="flex min-h-0 flex-1 flex-col">
        <div className="border-b border-line px-5 py-4">
          <div className="flex flex-wrap items-center gap-2">
            <h2 className="text-ui-title font-semibold text-ink">
              {target.step.label} result
            </h2>
            <Tag>Pipeline writes this result</Tag>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="border-b border-line px-5 py-4">
        <div className="flex flex-wrap items-center gap-2">
          <h2 className="text-ui-title font-semibold text-ink">{title}</h2>
          <Tag>
            {configuredSchema
              ? target.kind === "orientation" && target.autoReview
                ? "Adaptive contract"
                : "Review contract"
              : target.kind === "orientation"
                ? "Pipeline default"
                : "Managed Markdown"}
          </Tag>
          {target.kind === "step" && !target.step.enabled && (
            <Tag>Step disabled</Tag>
          )}
          {target.kind === "step" && target.publishesFindings && (
            <Tag>Published findings</Tag>
          )}
        </div>
        {description && (
          <p className="mt-1.5 max-w-3xl text-ui-meta leading-relaxed text-ink-muted">
            {description}
          </p>
        )}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-5">
        {isManagedText || isDefaultOrientation ? (
          <div className="max-w-3xl space-y-5">
            <div>
              <div className="mb-2 flex items-center justify-between gap-3">
                <SectionHeading level={3} look="label">
                  Effective provider schema
                </SectionHeading>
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
                className="overflow-x-auto rounded-ui-md border border-line bg-sunken p-4 font-mono text-ui-meta leading-relaxed text-ink"
              >
                {schemaText(
                  isManagedText
                    ? TEXT_ARTIFACT_SCHEMA
                    : DEFAULT_ORIENTATION_SCHEMA,
                )}
              </pre>
            </div>

            <div className="rounded-ui-md border border-line bg-surface p-4">
              <SectionHeading level={3}>
                {isManagedText
                  ? "Need structured JSON instead?"
                  : "Need particular fields in the overview?"}
              </SectionHeading>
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
                  <SectionHeading level={3}>
                    Live specialist catalog
                  </SectionHeading>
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
                    {plural(catalog.subjectCount, "subject specialist")} ·{" "}
                    {plural(catalog.methodCount, "method specialist")} ·{" "}
                    {plural(catalog.genreCount, "document genre")} ·{" "}
                    <span className="font-mono">
                      {catalog.revision.slice(0, 19)}…
                    </span>
                  </p>
                )}
                {resolutionError && (
                  <Notice
                    variant="inline"
                    tone="error"
                    role="alert"
                    className="mt-3"
                  >
                    Couldn’t resolve catalog references. {resolutionError}
                  </Notice>
                )}
              </section>
            )}
            {liveReference && (
              <section className="rounded-ui-md border border-line bg-sunken p-4">
                <SectionHeading level={3}>
                  Live contract reference:{" "}
                  <span className="font-mono">{liveReference}</span>
                </SectionHeading>
                <p className="mt-1 max-w-2xl text-ui-meta leading-relaxed text-ink-muted">
                  {liveReference === "checked-findings" ||
                  liveReference === "ranked-findings"
                    ? "Keep this reference to use the built-in checks and report assembly."
                    : "Replace the reference with a full schema to customize the format."}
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
                      <p className="max-w-xl text-ui-meta leading-relaxed text-ink-muted">
                        {reviewMode(parsedDraft["x-pipeline-review-mode"])
                          ?.description ??
                          "Use the selected materials and standard response format."}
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
                    <p className="max-w-md text-ui-meta leading-relaxed text-ink-muted">
                      Smaller groups can finish sooner but may repeat more
                      reads.
                    </p>
                  </div>
                )}
              </section>
            )}
            {shownStructure && (
              <div>
                <div className="mb-2 flex flex-wrap items-baseline gap-x-2">
                  <SectionHeading level={3} look="label">
                    Structure
                  </SectionHeading>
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
              <label
                htmlFor="artifact-schema-editor"
                className="ui-field-label"
              >
                Portable JSON Schema
              </label>
              <div className="flex flex-wrap gap-3">
                {target.kind === "step" && (
                  <Button
                    variant="link"
                    size="sm"
                    onClick={() => void insertFindingsSchema()}
                  >
                    Use findings schema
                  </Button>
                )}
                {target.kind === "step" && (
                  <Button
                    variant="link"
                    size="sm"
                    onClick={() => applyConfiguredSchema(ISSUES_SCHEMA)}
                  >
                    Use legacy issues schema
                  </Button>
                )}
                {!(target.kind === "orientation" && target.autoReview) && (
                  <Button
                    variant="link"
                    size="sm"
                    onClick={() => applyConfiguredSchema(null)}
                  >
                    {target.kind === "orientation"
                      ? "Use Pipeline default"
                      : "Return to Markdown output"}
                  </Button>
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
              aria-invalid={error ? true : undefined}
              aria-describedby={error ? errorId : undefined}
              className="min-h-[26rem] w-full resize-y rounded-ui-md border border-line-control bg-surface p-4 font-mono text-ui-label leading-relaxed text-ink"
            />
            {error && (
              <Notice variant="inline" tone="error" role="alert" id={errorId}>
                Invalid schema: {error}
              </Notice>
            )}
            {resolvedSchema && (
              <section className="rounded-ui-md border border-line bg-sunken p-4">
                <div className="mb-2 flex flex-wrap items-center justify-between gap-3">
                  <SectionHeading level={3} look="label">
                    Resolved provider schema
                  </SectionHeading>
                  <span className="text-ui-meta text-ink-muted">
                    Generated for the current catalog
                  </span>
                </div>
                <pre
                  aria-label="Resolved document overview schema"
                  className="max-h-[32rem] overflow-auto rounded-ui-md bg-surface p-3 font-mono text-ui-meta leading-relaxed text-ink"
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

            <section className="rounded-ui-md border border-line bg-surface p-4">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <SectionHeading level={3}>Provider schema</SectionHeading>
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
                <Notice
                  variant="inline"
                  tone="error"
                  role="alert"
                  className="mt-3"
                >
                  Couldn’t build the provider schema. {providerPreviewError}
                </Notice>
              )}
              {providerPreview && (
                <div className="mt-3 space-y-3">
                  <div className="flex flex-wrap items-center gap-2 text-ui-meta">
                    <span
                      className={`tabular-nums ${
                        providerPreview.bytes > providerPreview.limit
                          ? "text-warning"
                          : "text-ink-muted"
                      }`}
                    >
                      {(providerPreview.bytes / 1024).toFixed(1)} KiB of{" "}
                      {Math.round(providerPreview.limit / 1024)} KiB transport
                      budget
                    </span>
                    <Tag>Anthropic / Gemini: native constraint</Tag>
                    <Tag
                      tone={
                        providerPreview.openaiStrict ? "neutral" : "attention"
                      }
                    >
                      {providerPreview.openaiStrict
                        ? "OpenAI: strict decoding"
                        : "OpenAI: advisory + host validation"}
                    </Tag>
                  </div>
                  {!providerPreview.openaiStrict && (
                    <p className="text-ui-meta leading-relaxed text-ink-muted">
                      Optional properties keep OpenAI in advisory json_schema
                      mode. Pipeline still checks the result.
                    </p>
                  )}
                  <pre
                    aria-label="Provider schema preview"
                    className="max-h-[28rem] overflow-auto rounded-ui-md bg-sunken p-3 font-mono text-ui-meta leading-relaxed text-ink"
                  >
                    {schemaText(providerPreview.projected)}
                  </pre>
                </div>
              )}
            </section>

            {structureSchema && (
              <Fold title="Example response">
                <pre className="max-h-[20rem] overflow-auto rounded-ui-md bg-sunken p-3 font-mono text-ui-meta leading-relaxed text-ink">
                  {JSON.stringify(exampleInstance(structureSchema), null, 2)}
                </pre>
              </Fold>
            )}

            <Fold title="Supported schema keywords">
              <Facts>
                {DIALECT_KEYWORDS.map(([keyword, note]) => (
                  <Fact
                    key={keyword}
                    label={<span className="font-mono">{keyword}</span>}
                  >
                    {note}
                  </Fact>
                ))}
              </Facts>
            </Fold>
          </div>
        )}
      </div>
    </div>
  );
}
