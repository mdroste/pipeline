import { couldnt } from "../../lib/workbenchError";
import { memo, useEffect, useRef } from "react";
import Button from "../../ui/Button";
import Field from "../../ui/Field";
import SectionHeading from "../../ui/SectionHeading";
import Select from "../../ui/Select";
import Tooltip from "../../ui/Tooltip";
import Tag from "../../ui/Tag";
import { workflowSchemaClient } from "../../lib/workflowSchemaClient";
import { notify } from "../DialogService";
import type { ExtractionConfig } from "../../lib/workflowTypes";
import { ADAPTIVE_AGENT_COUNT_KEY } from "../../lib/autoReview";
import { WORKFLOW_PDF_METHODS } from "../../lib/pdfMethods";
import PromptEditor from "../PromptEditor";
import { MemoizedExtraInputsEditor as ExtraInputsEditor } from "./ProfileSettingsEditors";

function ExtractionEditor({
  extraction,
  advanced,
  onChange,
}: {
  extraction: ExtractionConfig;
  advanced: boolean;
  onChange: (patch: Partial<ExtractionConfig>) => void;
}) {
  const method = extraction.method ?? "";
  const hint = WORKFLOW_PDF_METHODS.find(
    (option) => option.value === method,
  )?.description;
  const inputMode = extraction.input_mode || "document";

  return (
    <div className="flex-1 flex flex-col min-h-0 overflow-y-auto">
      <div className="p-4 space-y-5">
        <SectionHeading level={3}>Input and PDF reading</SectionHeading>

        <Field label="Input mode">
          {(field) => (
            <Select
              id={field.id}
              labelledBy={field.labelId}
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
                  description: "Steps open the files they need.",
                },
                {
                  value: "none",
                  label: "None",
                  description: "Steps run from their prompts alone.",
                },
              ]}
            />
          )}
        </Field>

        {/* Extra named inputs */}
        <ExtraInputsEditor
          slots={extraction.extra_inputs ?? []}
          advanced={advanced}
          onChange={(extra_inputs) => onChange({ extra_inputs })}
        />

        <Field
          label="Method"
          help={inputMode !== "document" ? "Used only for documents." : hint}
        >
          {(field) => (
            <Select
              id={field.id}
              labelledBy={field.labelId}
              describedBy={field.describedBy}
              className="w-full"
              value={method}
              onChange={(next) => onChange({ method: next })}
              options={WORKFLOW_PDF_METHODS.map(({ value, label }) => ({
                value,
                label,
              }))}
            />
          )}
        </Field>

        <div className="text-ui-meta text-ink-muted leading-relaxed border-t border-line pt-3">
          Set speed, memory and image options in Settings → Reviews → PDF
          reading.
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
          couldnt("load the default document preparation prompt", error),
          "error",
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
          couldnt("load the default document overview schema", error),
          "error",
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
          couldnt("load the specialist prompt and format", error),
          "error",
        );
      }
    }
  };

  return (
    <div className="flex-1 flex flex-col min-h-0">
      <div className="p-4 border-b border-line space-y-3">
        <div>
          <SectionHeading level={3} className="mb-1">
            Prepare the document
          </SectionHeading>
          <p className="text-ui-meta text-ink-muted leading-relaxed">
            {autoReview
              ? "Also chooses the subject and methods reviewers."
              : "Steps that read the overview receive it as {orientation}."}
          </p>
        </div>
        <div className="flex items-center gap-2">
          <Tag>Required</Tag>
          <span className="text-ui-body font-medium text-ink">
            Runs before every review
          </span>
          <Tag className="ml-auto">
            {schema ? "Schema configured" : "Object-only schema"}
          </Tag>
        </div>
      </div>

      <div className="p-4 border-b border-line flex items-center justify-between">
        <SectionHeading level={4}>Prompt</SectionHeading>
        <div className="flex flex-wrap items-center gap-1">
          {autoReview ? (
            // A plain survey prompt (or an empty override, which falls back
            // to the stock paper survey) cannot produce the validated
            // review_plan this workflow's schema requires — every run would
            // fail orientation. Offer only the generated router prompt.
            <Tooltip label="Brings back the built-in prompt and its output format. The number of specialists is kept.">
              <Button
                size="sm"
                variant="quiet"
                onClick={() => void restoreRouterPrompt()}
              >
                Restore the specialist prompt and format
              </Button>
            </Tooltip>
          ) : (
            <>
              <Tooltip label="Works for any input.">
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() => void insertDefault("orientation_generic")}
                >
                  Insert the general prompt
                </Button>
              </Tooltip>
              <Tooltip label="Looks through the files in a folder.">
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() => void insertDefault("orientation_folder")}
                >
                  Insert the folder prompt
                </Button>
              </Tooltip>
              <Tooltip label="Covers sections, theorems, tables and notation.">
                <Button
                  size="sm"
                  variant="quiet"
                  onClick={() => void insertDefault("orientation")}
                >
                  Insert the paper prompt
                </Button>
              </Tooltip>
              <Tooltip label="Clears this prompt, so the built-in one is used.">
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
            Catalog placeholders become the current specialists when a review
            starts.
          </p>
        )}
        {prompt.trim() === "" && (
          <p className="text-ui-meta text-ink-muted mt-2 leading-relaxed shrink-0">
            Empty. The built-in prompt is used.
          </p>
        )}
      </div>
    </div>
  );
}

export const MemoizedExtractionEditor = memo(ExtractionEditor);
export const MemoizedOrientationEditor = memo(OrientationEditor);
