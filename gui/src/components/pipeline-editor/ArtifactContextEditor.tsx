import { memo } from "react";
import type {
  ArtifactSelector,
  InputSlot,
  NamedInputArtifactPart,
  PrimaryArtifactPart,
  StepArtifactPart,
  StepConfig,
  StepContext,
} from "../../lib/workflowTypes";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import { defaultStepContext, primaryPartsForMode } from "./stepContext";
import useShownWhenSet from "./useShownWhenSet";

function replaceArtifactSelector(
  include: ArtifactSelector[],
  matches: (selector: ArtifactSelector) => boolean,
  replacement: ArtifactSelector | null,
): ArtifactSelector[] {
  const next = include.filter((selector) => !matches(selector));
  if (replacement) next.push(replacement);
  return next;
}

/** One set of parts a step can read, as checkboxes under a shared name. */
function Parts<T extends string>({
  name,
  parts,
  selected,
  onChange,
}: {
  name: string;
  parts: Array<[T, string]>;
  selected: readonly T[];
  onChange: (part: T, checked: boolean) => void;
}) {
  return (
    <div
      role="group"
      aria-label={name}
      className="flex shrink-0 flex-wrap gap-x-4 gap-y-1"
    >
      {parts.map(([part, label]) => (
        <Checkbox
          key={part}
          label={label}
          checked={selected.includes(part)}
          onChange={(checked) => onChange(part, checked)}
        />
      ))}
    </div>
  );
}

const PRIMARY_PARTS: Array<[PrimaryArtifactPart, string]> = [
  ["text", "Readable text"],
  ["structure", "Document structure"],
  ["visuals", "Pages and figures"],
  ["source", "Original source"],
];
const NAMED_PARTS: Array<[NamedInputArtifactPart, string]> = [
  ["text", "Extracted text"],
  ["source", "Original source"],
];
const STEP_PARTS: Array<[StepArtifactPart, string]> = [
  ["report", "Report"],
  ["files", "Files"],
];

/** The filter for an earlier step's files: Advanced, unless one is set. */
function FileFilter({
  label,
  value,
  advanced,
  scope,
  onChange,
}: {
  label: string;
  value: string;
  advanced: boolean;
  scope: string;
  onChange: (glob: string) => void;
}) {
  if (!useShownWhenSet(advanced, !!value, scope)) return null;
  return (
    <TextField
      className="mt-1.5"
      label={`File filter for ${label}`}
      hideLabel
      inputClassName="font-mono"
      value={value}
      onChange={(event) => onChange(event.target.value)}
      placeholder="All files, or filter with a glob such as **/*.csv"
    />
  );
}

/** What a step can read: presets, then each kind of material. */
function ArtifactContextEditor({
  step,
  otherSteps,
  defaultReportStepIds,
  namedInputs,
  inputMode,
  surveyEnabled,
  advanced = true,
  onChange,
}: {
  step: StepConfig;
  otherSteps: Array<Pick<StepConfig, "id" | "label">>;
  defaultReportStepIds: string[];
  namedInputs: InputSlot[];
  inputMode: string;
  surveyEnabled: boolean;
  /** The editor's detail level. */
  advanced?: boolean;
  onChange: (context: StepContext) => void;
}) {
  const include = step.context?.include ?? [];
  const primary = include.find(
    (selector): selector is Extract<ArtifactSelector, { kind: "primary" }> =>
      selector.kind === "primary",
  );
  const hasSurvey = include.some((selector) => selector.kind === "survey");
  const availablePrimary = primaryPartsForMode(inputMode);

  const setInclude = (next: ArtifactSelector[]) =>
    onChange({ ...step.context, include: next });
  const setPrimaryPart = (part: PrimaryArtifactPart, checked: boolean) => {
    const parts = new Set(primary?.parts ?? []);
    if (checked) parts.add(part);
    else parts.delete(part);
    setInclude(
      replaceArtifactSelector(
        include,
        (selector) => selector.kind === "primary",
        parts.size ? { kind: "primary", parts: [...parts] } : null,
      ),
    );
  };
  const setSurvey = (checked: boolean) => {
    setInclude(
      replaceArtifactSelector(
        include,
        (selector) => selector.kind === "survey",
        checked ? { kind: "survey" } : null,
      ),
    );
  };
  const setNamedPart = (
    key: string,
    part: NamedInputArtifactPart,
    checked: boolean,
  ) => {
    const existing = include.find(
      (
        selector,
      ): selector is Extract<ArtifactSelector, { kind: "named_input" }> =>
        selector.kind === "named_input" && selector.key === key,
    );
    const parts = new Set(existing?.parts ?? []);
    if (checked) parts.add(part);
    else parts.delete(part);
    setInclude(
      replaceArtifactSelector(
        include,
        (selector) => selector.kind === "named_input" && selector.key === key,
        parts.size ? { kind: "named_input", key, parts: [...parts] } : null,
      ),
    );
  };
  const setStepPart = (
    producer: string,
    part: StepArtifactPart,
    checked: boolean,
  ) => {
    const existing = include.find(
      (selector): selector is Extract<ArtifactSelector, { kind: "step" }> =>
        selector.kind === "step" && selector.step === producer,
    );
    const parts = new Set(existing?.parts ?? []);
    if (checked) parts.add(part);
    else parts.delete(part);
    setInclude(
      replaceArtifactSelector(
        include,
        (selector) => selector.kind === "step" && selector.step === producer,
        parts.size
          ? {
              kind: "step",
              step: producer,
              parts: [...parts],
              // A filter without the files it is for can't be saved.
              ...(existing?.glob && parts.has("files")
                ? { glob: existing.glob }
                : {}),
            }
          : null,
      ),
    );
  };
  const setStepGlob = (producer: string, glob: string) => {
    const existing = include.find(
      (selector): selector is Extract<ArtifactSelector, { kind: "step" }> =>
        selector.kind === "step" && selector.step === producer,
    );
    if (!existing) return;
    setInclude(
      replaceArtifactSelector(
        include,
        (selector) => selector.kind === "step" && selector.step === producer,
        { ...existing, ...(glob ? { glob } : { glob: undefined }) },
      ),
    );
  };

  const standardContext = () =>
    defaultStepContext(
      step.phase,
      inputMode,
      surveyEnabled,
      defaultReportStepIds.map((id) => ({ id, enabled: true })),
    );
  const reportsOnly = (): StepContext => ({
    include: defaultReportStepIds.map((producer) => ({
      kind: "step",
      step: producer,
      parts: ["report"],
    })),
  });

  return (
    <div className="space-y-2.5">
      <h4 className="ui-field-label">What this step can read</h4>

      <div className="flex flex-wrap gap-1">
        <Button size="sm" onClick={() => onChange(standardContext())}>
          Standard
        </Button>
        <Button
          size="sm"
          disabled={!availablePrimary.length}
          onClick={() =>
            onChange({
              include: availablePrimary.length
                ? [{ kind: "primary", parts: availablePrimary }]
                : [],
              ...(step.kind !== "analyzer" && { attachments: false }),
            })
          }
        >
          Document only
        </Button>
        {step.phase === "sequential" && (
          <Button size="sm" onClick={() => onChange(reportsOnly())}>
            Prior reports
          </Button>
        )}
        <Button size="sm" onClick={() => onChange({ include: [] })}>
          Nothing
        </Button>
      </div>

      <div className="divide-y divide-line border-y border-line">
        <div className="space-y-1 py-2">
          <p className="ui-section-label">Primary input</p>
          {availablePrimary.length ? (
            <Parts
              name="Primary input"
              parts={PRIMARY_PARTS.filter(([part]) =>
                availablePrimary.includes(part),
              )}
              selected={primary?.parts ?? []}
              onChange={setPrimaryPart}
            />
          ) : (
            <p className="text-ui-meta text-ink-muted">
              This workflow has no primary input.
            </p>
          )}
        </div>

        {step.kind !== "analyzer" && (
          <div className="py-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-ui-label">Optional documents</span>
              <Select
                size="sm"
                align="end"
                label="Optional documents"
                value={
                  step.context.attachments == null
                    ? "auto"
                    : step.context.attachments
                      ? "always"
                      : "never"
                }
                onChange={(value) =>
                  onChange({
                    include,
                    ...(value !== "auto" && {
                      attachments: value === "always",
                    }),
                  })
                }
                options={[
                  { value: "auto", label: "Auto" },
                  { value: "always", label: "Always" },
                  { value: "never", label: "Never" },
                ]}
              />
            </div>
            <p className="mt-1 text-ui-meta text-ink-muted">
              {step.context.attachments == null
                ? "With Auto, this step can read attached files and folders if you select any part of the primary input."
                : step.context.attachments
                  ? "This step can read attached files and folders even without the primary input."
                  : "This step cannot open files or folders added under Optional documents."}
            </p>
          </div>
        )}

        <Checkbox
          className="py-2"
          label="Document overview"
          description={surveyEnabled ? undefined : "Off for this workflow."}
          checked={hasSurvey}
          disabled={!surveyEnabled}
          onChange={setSurvey}
        />

        {namedInputs.map((slot) => {
          const selector = include.find(
            (
              item,
            ): item is Extract<ArtifactSelector, { kind: "named_input" }> =>
              item.kind === "named_input" && item.key === slot.key,
          );
          return (
            <div key={slot.key} className="space-y-1 py-2">
              <p className="ui-section-label">
                {slot.label || slot.key}{" "}
                <span className="font-mono font-normal">({slot.key})</span>
              </p>
              <Parts
                name={slot.label || slot.key}
                parts={NAMED_PARTS}
                selected={selector?.parts ?? []}
                onChange={(part, checked) =>
                  setNamedPart(slot.key, part, checked)
                }
              />
            </div>
          );
        })}

        {step.phase === "parallel" && otherSteps.length > 0 && (
          <p className="py-2 text-ui-meta text-ink-muted">
            Only a sequential step can read other steps’ reports and files.
          </p>
        )}

        {step.phase === "sequential" &&
          otherSteps.map((producer) => {
            const selector = include.find(
              (item): item is Extract<ArtifactSelector, { kind: "step" }> =>
                item.kind === "step" && item.step === producer.id,
            );
            return (
              <div key={producer.id} className="py-2">
                <div className="flex items-center justify-between gap-2">
                  <p className="ui-section-label truncate">
                    {producer.label}{" "}
                    <span className="font-mono font-normal">
                      ({producer.id})
                    </span>
                  </p>
                  <Parts
                    name={producer.label}
                    parts={STEP_PARTS}
                    selected={selector?.parts ?? []}
                    onChange={(part, checked) =>
                      setStepPart(producer.id, part, checked)
                    }
                  />
                </div>
                {selector?.parts.includes("files") && (
                  <FileFilter
                    label={producer.label}
                    value={selector.glob ?? ""}
                    advanced={advanced}
                    scope={step.id}
                    onChange={(glob) => setStepGlob(producer.id, glob)}
                  />
                )}
              </div>
            );
          })}
      </div>
    </div>
  );
}

export default memo(ArtifactContextEditor);
