import { workbenchErrorMessage } from "../../lib/workbenchError";
import { memo, useEffect, useRef } from "react";
import Button from "../../ui/Button";
import Select from "../../ui/Select";
import Tooltip from "../../ui/Tooltip";
import Tag from "../../ui/Tag";
import { workflowSchemaClient } from "../../lib/workflowSchemaClient";
import { notify } from "../DialogService";
import type { ExtractionConfig } from "../../lib/workflowTypes";
import { ADAPTIVE_AGENT_COUNT_KEY } from "../../lib/autoReview";
import PromptEditor from "../PromptEditor";
import { MemoizedExtraInputsEditor as ExtraInputsEditor } from "./ProfileSettingsEditors";

const EXTRACTION_METHODS: { value: string; label: string; hint: string }[] = [
  {
    value: "",
    label: "Inherit from global Settings",
    hint: "Use whatever PDF extractor is configured globally.",
  },
  {
    value: "auto",
    label: "Auto",
    hint: "Try the global setting; same as inherit.",
  },
  {
    value: "local",
    label: "On this computer",
    hint: "Uses the Full Parser if it’s installed, otherwise pdftotext. Never sends the PDF to a model.",
  },
  {
    value: "llm",
    label: "LLM",
    hint: "Your selected model transcribes the PDF a few pages at a time, with checks for missing text. Slower, but retains equations and original typos.",
  },
  {
    value: "paddleocr-vl-full",
    label: "Full Parser (local)",
    hint: "Read the PDF locally, preserving reading order, headings, equations, and tables that span pages. Uses Pipeline’s installed parser.",
  },
  {
    value: "pdftotext",
    label: "pdftotext (basic)",
    hint: "Fast, but equations are lost. Uses bundled poppler.",
  },
];

function ExtractionEditor({
  extraction,
  onChange,
}: {
  extraction: ExtractionConfig;
  onChange: (patch: Partial<ExtractionConfig>) => void;
}) {
  const method = extraction.method ?? "";
  const hint = EXTRACTION_METHODS.find((m) => m.value === method)?.hint;
  const inputMode = extraction.input_mode || "document";

  return (
    <div className="flex-1 flex flex-col min-h-0 overflow-y-auto">
      <div className="p-4 space-y-5">
        <div>
          <h3 className="text-sm font-semibold text-ink mb-1">
            Input & PDF Extraction
          </h3>
          <p className="text-xs text-ink-muted leading-relaxed">
            Choose the input type and how Pipeline reads its text before the
            review starts.
          </p>
        </div>

        <div>
          <label className="block text-ui-label font-medium text-ink mb-1.5">
            Input mode (per review)
          </label>
          <Select
            label="Review input mode"
            className="w-full"
            value={inputMode}
            onChange={(input_mode) => onChange({ input_mode })}
            options={[
              {
                value: "document",
                label: "Document",
                description: "A PDF, LaTeX, Word, or PowerPoint file.",
              },
              {
                value: "folder",
                label: "Folder",
                description:
                  "Inventory a directory; steps read files on demand.",
              },
              {
                value: "none",
                label: "None",
                description: "Run from the step prompts alone.",
              },
            ]}
          />
          <p className="text-ui-meta text-ink-muted mt-1.5 leading-relaxed">
            Selecting a folder in the main window uses folder mode
            automatically, whatever this is set to.
          </p>
        </div>

        {/* Extra named inputs */}
        <ExtraInputsEditor
          slots={extraction.extra_inputs ?? []}
          onChange={(extra_inputs) => onChange({ extra_inputs })}
        />

        {inputMode !== "document" ? (
          <div className="text-ui-meta text-ink-muted leading-relaxed border-t border-line pt-3">
            Extraction settings below apply only to document inputs.
          </div>
        ) : null}

        <div>
          <label className="block text-ui-label font-medium text-ink mb-1.5">
            Method (per review)
          </label>
          <Select
            label="PDF extraction method"
            className="w-full"
            value={method}
            onChange={(next) => onChange({ method: next })}
            options={EXTRACTION_METHODS.map(({ value, label }) => ({
              value,
              label,
            }))}
          />
          {hint && (
            <p className="text-ui-meta mt-1.5 leading-relaxed text-ink-muted">
              {hint}
            </p>
          )}
        </div>

        <div className="text-ui-meta text-ink-muted leading-relaxed border-t border-line pt-3">
          Pipeline uses the PDF method you choose and stops if it cannot read
          the document completely. Adjust speed, memory, OCR, and image options
          in Settings → Reviews → PDF extraction. LaTeX files are read directly.
        </div>
      </div>
    </div>
  );
}

function OrientationEditor({
  prompt,
  schema,
  inputMode,
  autoReview = false,
  profileId,
  onPromptChange,
  onSchemaChange,
}: {
  prompt: string;
  schema?: Record<string, unknown> | null;
  inputMode: string;
  autoReview?: boolean;
  /** Selects a built-in's own stock router when restoring defaults. */
  profileId?: string;
  onPromptChange: (p: string) => void;
  onSchemaChange: (schema: Record<string, unknown> | null) => void;
}) {
  const resetRequest = useRef(0);
  const mounted = useRef(true);
  useEffect(
    () => () => {
      mounted.current = false;
      resetRequest.current += 1;
    },
    [],
  );

  const insertDefault = async (name: string) => {
    const request = ++resetRequest.current;
    try {
      const defaults = await workflowSchemaClient.orientationDefaults({ name });
      if (mounted.current && request === resetRequest.current) {
        onPromptChange(defaults.prompt);
        onSchemaChange(defaults.schema);
      }
    } catch (error) {
      if (mounted.current && request === resetRequest.current) {
        notify(
          `Couldn't load the default document preparation prompt. ${workbenchErrorMessage(error)}`,
        );
      }
    }
  };

  const restoreDefault = async () => {
    const request = ++resetRequest.current;
    const name = inputMode === "folder" ? "orientation_folder" : "orientation";
    try {
      const defaults = await workflowSchemaClient.orientationDefaults({ name });
      if (mounted.current && request === resetRequest.current) {
        onPromptChange("");
        onSchemaChange(defaults.schema);
      }
    } catch (error) {
      if (mounted.current && request === resetRequest.current) {
        notify(
          `Couldn't load the default document overview schema. ${workbenchErrorMessage(error)}`,
        );
      }
    }
  };

  const changePrompt = (next: string) => {
    resetRequest.current += 1;
    onPromptChange(next);
  };

  const restoreRouterPrompt = async () => {
    const request = ++resetRequest.current;
    try {
      // The router prompt lists the live catalog's subjects, methods, and
      // genres; the saved schema must match it or newer routing picks fail
      // validation. Restore both together, keeping only the configured
      // adaptive-agent count from the current schema. Built-ins restore
      // their own pair (Fast's method cap, Slide Review's genre pin).
      const defaults = await workflowSchemaClient.autoOrientationDefaults({
        profileId,
      });
      if (mounted.current && request === resetRequest.current) {
        const nextSchema = { ...defaults.schema };
        const count = schema?.[ADAPTIVE_AGENT_COUNT_KEY];
        if (count !== undefined) {
          nextSchema[ADAPTIVE_AGENT_COUNT_KEY] = count;
        }
        onPromptChange(defaults.prompt);
        onSchemaChange(nextSchema);
      }
    } catch (error) {
      if (mounted.current && request === resetRequest.current) {
        notify(
          `Couldn't load the adaptive router prompt and schema. ${workbenchErrorMessage(error)}`,
        );
      }
    }
  };

  return (
    <div className="flex-1 flex flex-col min-h-0">
      <div className="p-4 border-b border-line space-y-3">
        <div>
          <h3 className="text-sm font-semibold text-ink mb-1">
            Prepare the document
          </h3>
          <p className="text-xs text-ink-muted leading-relaxed">
            {autoReview ? (
              <>
                Prepare the document overview and choose subject and methods
                reviewers.
              </>
            ) : (
              <>
                Prepares a document overview before the review starts. Steps
                that select the overview receive it through {"{orientation}"}.
                The prompt and output schema determine what it contains.
              </>
            )}
          </p>{" "}
          {autoReview && (
            <details className="mt-2 text-xs text-ink-muted">
              <summary>Preparation details</summary>
              <p className="mt-1">
                The planner starts with relevant reviewers and can look up more
                reviewers or supporting passages. Pipeline saves the document
                overview and review plan separately.
              </p>
            </details>
          )}{" "}
        </div>{" "}
        <div className="flex items-center gap-2">
          <Tag>Required</Tag>
          <span className="text-sm font-medium text-ink">
            Runs before every review
          </span>
          <Tag className="ml-auto">
            {schema ? "Schema configured" : "Object-only schema"} · Schemas
          </Tag>
        </div>
      </div>

      <div className="p-4 border-b border-line flex items-center justify-between">
        <label className="text-sm font-medium text-ink">Prompt</label>
        <div className="flex items-center gap-3">
          {autoReview ? (
            // A plain survey prompt (or an empty override, which falls back
            // to the stock paper survey) cannot produce the validated
            // review_plan this workflow's schema requires — every run would
            // fail orientation. Offer only the generated router prompt.
            <Tooltip label="Restore the generated document preparation and review planning prompt and its matching output schema. A configured adaptive-agent count is kept.">
              <Button
                size="sm"
                variant="quiet"
                onClick={() => void restoreRouterPrompt()}
              >
                Restore adaptive router prompt & schema
              </Button>
            </Tooltip>
          ) : (
            <>
              <Tooltip label="Insert the generic survey prompt (works for any input).">
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() => void insertDefault("orientation_generic")}
                >
                  Insert generic survey
                </Button>
              </Tooltip>
              <Tooltip label="Insert the folder survey prompt (explores the folder with the Read tool).">
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() => void insertDefault("orientation_folder")}
                >
                  Insert folder survey
                </Button>
              </Tooltip>
              <Tooltip label="Insert the paper-review survey prompt (sections, theorems, tables, notation).">
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() => void insertDefault("orientation")}
                >
                  Insert paper survey
                </Button>
              </Tooltip>
              <Tooltip label="Clear the override; the default template will be used.">
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() => void restoreDefault()}
                  disabled={prompt.trim() === ""}
                >
                  Use default
                </Button>
              </Tooltip>
            </>
          )}
        </div>
      </div>
      <div className="flex-1 min-h-0 p-4 flex flex-col">
        <div className="flex-1 min-h-0">
          <PromptEditor
            value={prompt}
            onChange={changePrompt}
            context={{ kind: "orientation", autoReview }}
            ariaLabel="Document overview prompt"
          />
        </div>
        {autoReview && (
          <p className="text-ui-meta text-ink-muted mt-2 leading-relaxed shrink-0">
            Pipeline fills the catalog placeholders with the current specialist
            list when the review starts. Browse the Catalog tabs to see those
            specialists.
          </p>
        )}
        {prompt.trim() === "" && (
          <p className="text-ui-meta text-ink-muted mt-2 leading-relaxed shrink-0">
            Empty — using the bundled default:{" "}
            <span className="font-mono">prompts/orientation.md</span> for
            document inputs,{" "}
            <span className="font-mono">prompts/orientation_folder.md</span> for
            folder inputs (overridable at{" "}
            <span className="font-mono">~/.pipeline/prompts/</span>). Stock
            prompts adapt to the input mode; a customized prompt is used as-is.
          </p>
        )}
      </div>
    </div>
  );
}

// --- Step row ---

export const MemoizedExtractionEditor = memo(ExtractionEditor);
export const MemoizedOrientationEditor = memo(OrientationEditor);
