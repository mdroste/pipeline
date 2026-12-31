import { memo, useState } from "react";
import useDraftText from "../../hooks/useDraftText";
import type { StepConfig } from "../../lib/workflowTypes";
import Checkbox from "../../ui/Checkbox";
import Field from "../../ui/Field";
import NumberField from "../../ui/NumberField";
import Select from "../../ui/Select";
import TextField from "../../ui/TextField";
import useShownWhenSet from "./useShownWhenSet";

/** A condition value as typed. A string that would read as JSON keeps its
 *  quotes, so it stays a string when the field commits again. */
function surveyValueText(value: unknown): string {
  if (value === undefined) return "";
  if (typeof value !== "string") return JSON.stringify(value);
  try {
    JSON.parse(value);
    return JSON.stringify(value);
  } catch {
    return value;
  }
}

/** JSON where the text is JSON, otherwise the text itself. Blank means no
 *  value, and so does `null`, which the saved condition cannot hold. */
function parseSurveyValue(text: string): unknown {
  if (!text.trim()) return undefined;
  try {
    return JSON.parse(text) ?? undefined;
  } catch {
    return text;
  }
}

function SurveyValueField({
  label,
  placeholder,
  value,
  onCommit,
}: {
  label: string;
  placeholder: string;
  value: unknown;
  onCommit: (value: unknown) => void;
}) {
  const draft = useDraftText(surveyValueText(value), (text) =>
    onCommit(parseSurveyValue(text)),
  );
  return (
    <TextField
      label={label}
      hideLabel
      placeholder={placeholder}
      inputClassName="font-mono"
      {...draft}
    />
  );
}

/** Everything about when a step runs, and its standing instructions. Basic
 *  shows the run condition with a plain-text match; the rest is Advanced,
 *  unless the step already uses it. What a step reads is
 *  ArtifactContextEditor. */
function AdvancedStepOptions({
  step,
  otherSteps,
  conditionStepIds,
  advanced = true,
  modelFields = true,
  onChange,
}: {
  step: StepConfig;
  otherSteps: Array<Pick<StepConfig, "id" | "label">>;
  conditionStepIds: string[];
  /** The editor's detail level. */
  advanced?: boolean;
  /** False for steps that make no model call (pipeline checks): the backend
   *  rejects system instructions and fan-out on them. A value already set
   *  stays visible so it can be cleared. */
  modelFields?: boolean;
  onChange: (patch: Partial<StepConfig>) => void;
}) {
  const cond = step.run_if ?? null;
  const condKind = cond?.kind ?? "none";
  // "Contains the text" writes an escaped pattern so conditions are
  // authorable without regular expressions; patterns stay available.
  const escapeRegex = (text: string) =>
    text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const unescapeRegex = (pattern: string) =>
    pattern.replace(/\\([.*+?^${}()|[\]\\])/g, "$1");
  const isPlainPattern = (pattern: string) =>
    escapeRegex(unescapeRegex(pattern)) === pattern;
  const [forcedPatternFor, setForcedPatternFor] = useState<string | null>(null);
  const textMode =
    cond?.kind === "output_matches" &&
    forcedPatternFor !== step.id &&
    isPlainPattern(cond.pattern);
  // A condition written by hand can ask that the pointer be absent. A value
  // typed for it replaces that, and clearing the value brings it back.
  const [absentFor, setAbsentFor] = useState<string | null>(null);
  const wantsAbsent =
    cond?.kind === "survey_path" &&
    (cond.exists === undefined ? absentFor === step.id : !cond.exists);
  const stepLabel = (id: string) =>
    otherSteps.find((candidate) => candidate.id === id)?.label ?? id;

  const showsInstructions =
    useShownWhenSet(advanced, !!step.system_prompt, step.id) &&
    (modelFields || !!step.system_prompt);
  const showsAfter = useShownWhenSet(advanced, !!step.after?.length, step.id);
  const showsOverview = useShownWhenSet(
    advanced,
    condKind === "survey_path",
    step.id,
  );
  const showsPattern = useShownWhenSet(
    advanced,
    cond?.kind === "output_matches" && !textMode,
    step.id,
  );
  const showsRepeat =
    useShownWhenSet(advanced, !!step.for_each, step.id) &&
    (modelFields || !!step.for_each);

  const setCondKind = (kind: string) => {
    if (kind === "none") return onChange({ run_if: null });
    if (kind === "output_matches")
      return onChange({
        run_if: {
          kind: "output_matches",
          step: conditionStepIds[0] ?? "",
          pattern: "",
        },
      });
    return onChange({
      run_if: { kind: "survey_path", pointer: "", exists: true },
    });
  };

  return (
    <div className="space-y-4">
      {showsInstructions && (
        <TextField
          label="Standing instructions"
          multiline
          rows={5}
          inputClassName="font-mono"
          value={step.system_prompt ?? ""}
          onChange={(event) => onChange({ system_prompt: event.target.value })}
          placeholder="Role, evidence standards and writing instructions"
          help="Variables are not filled in here."
        />
      )}

      {/* Order-only dependencies */}
      {showsAfter && (
        <fieldset className="space-y-1.5">
          <legend className="ui-field-label">Wait for (order only)</legend>
          {otherSteps.length ? (
            <div className="flex flex-wrap gap-x-4 gap-y-1.5">
              {otherSteps.map((producer) => (
                <Checkbox
                  key={producer.id}
                  label={producer.label}
                  checked={(step.after ?? []).includes(producer.id)}
                  onChange={(checked) =>
                    onChange({
                      after: checked
                        ? [...(step.after ?? []), producer.id]
                        : (step.after ?? []).filter((id) => id !== producer.id),
                    })
                  }
                />
              ))}
            </div>
          ) : (
            <p className="text-ui-meta text-ink-muted">No other steps.</p>
          )}
        </fieldset>
      )}

      {/* run_if condition */}
      <div className="space-y-1.5">
        <p className="ui-field-label">Run only if…</p>
        <Select
          size="sm"
          label="Run condition"
          className="w-full"
          value={condKind}
          onChange={setCondKind}
          options={[
            { value: "none", label: "Always run" },
            {
              value: "output_matches",
              label: "An earlier step’s report matches",
              disabled: conditionStepIds.length === 0,
            },
            ...(showsOverview
              ? [
                  {
                    value: "survey_path",
                    label: "The document overview matches",
                  },
                ]
              : []),
          ]}
        />
        {cond?.kind === "output_matches" && (
          <div className="space-y-1.5">
            <p className="text-ui-meta text-ink-muted">
              Runs only when the report from “{stepLabel(cond.step)}”{" "}
              {cond.negate ? "does not " : ""}
              {textMode
                ? cond.pattern
                  ? `contain${cond.negate ? "" : "s"} “${unescapeRegex(cond.pattern)}”`
                  : `contain${cond.negate ? "" : "s"} the text below`
                : `match${cond.negate ? "" : "es"} the pattern /${cond.pattern}/`}
              .
            </p>
            <Select
              size="sm"
              label="Condition source step"
              className="w-full"
              value={cond.step}
              onChange={(id) => onChange({ run_if: { ...cond, step: id } })}
              options={[
                ...(!conditionStepIds.includes(cond.step) && cond.step
                  ? [
                      {
                        value: cond.step,
                        label: `${stepLabel(cond.step)} (not upstream)`,
                        disabled: true,
                      },
                    ]
                  : []),
                ...conditionStepIds.map((id) => ({
                  value: id,
                  label: stepLabel(id),
                })),
              ]}
            />
            <div className="flex items-start gap-1.5">
              {showsPattern && (
                <Select
                  label="Condition match mode"
                  className="shrink-0"
                  value={textMode ? "text" : "pattern"}
                  onChange={(mode) => {
                    if (mode === "pattern") {
                      setForcedPatternFor(step.id);
                    } else {
                      setForcedPatternFor(null);
                      onChange({
                        run_if: {
                          ...cond,
                          pattern: escapeRegex(unescapeRegex(cond.pattern)),
                        },
                      });
                    }
                  }}
                  options={[
                    { value: "text", label: "Contains the text" },
                    {
                      value: "pattern",
                      label: "Matches the pattern (regex)",
                    },
                  ]}
                />
              )}
              <TextField
                className="min-w-0 flex-1"
                label={
                  textMode ? "Condition text" : "Condition regular expression"
                }
                hideLabel
                inputClassName={textMode ? "" : "font-mono"}
                value={textMode ? unescapeRegex(cond.pattern) : cond.pattern}
                onChange={(event) =>
                  onChange({
                    run_if: {
                      ...cond,
                      pattern: textMode
                        ? escapeRegex(event.target.value)
                        : event.target.value,
                    },
                  })
                }
                placeholder={
                  textMode
                    ? "e.g. major revision"
                    : "regular expression, e.g. major revision|reject"
                }
              />
            </div>
            <Checkbox
              label="Run when it does not match"
              checked={!!cond.negate}
              onChange={(negate) => onChange({ run_if: { ...cond, negate } })}
            />
          </div>
        )}
        {cond?.kind === "survey_path" && (
          <div className="space-y-1.5">
            <TextField
              label="Survey JSON pointer"
              hideLabel
              inputClassName="font-mono"
              value={cond.pointer}
              onChange={(event) =>
                onChange({ run_if: { ...cond, pointer: event.target.value } })
              }
              placeholder="JSON pointer, e.g. /metadata/paper_type"
            />
            <SurveyValueField
              label="Survey value to equal"
              value={cond.equals}
              onCommit={(value) => {
                if (value === undefined) {
                  const { equals: _drop, ...rest } = cond;
                  onChange({ run_if: { ...rest, exists: !wantsAbsent } });
                  return;
                }
                setAbsentFor(wantsAbsent ? step.id : null);
                onChange({
                  run_if: {
                    kind: "survey_path",
                    pointer: cond.pointer,
                    equals: value,
                  },
                });
              }}
              placeholder='equals (optional), e.g. "empirical" or true'
            />
            <SurveyValueField
              label="Survey array value to contain"
              value={cond.contains}
              onCommit={(value) => {
                if (value === undefined) {
                  const { contains: _drop, ...rest } = cond;
                  onChange({ run_if: { ...rest, exists: !wantsAbsent } });
                  return;
                }
                setAbsentFor(wantsAbsent ? step.id : null);
                onChange({
                  run_if: {
                    kind: "survey_path",
                    pointer: cond.pointer,
                    contains: value,
                  },
                });
              }}
              placeholder='array contains (optional), e.g. "formal_proofs"'
            />
            <p className="text-ui-meta text-ink-muted">
              Set either an exact value or an array member. Leave both blank to
              require only that the pointer{" "}
              {wantsAbsent ? "is absent" : "exists"}.
            </p>
          </div>
        )}
      </div>

      {/* Fan-out (map) */}
      {showsRepeat && (
        <div className="space-y-1.5">
          <Checkbox
            label="Run once for each item"
            description={
              step.phase === "sequential"
                ? "Only a step that runs independently can repeat for each item."
                : undefined
            }
            checked={!!step.for_each}
            disabled={step.phase === "sequential" && !step.for_each}
            onChange={(checked) =>
              onChange({ for_each: checked ? { glob: "*", max: 20 } : null })
            }
          />
          {step.for_each && (
            <div className="space-y-1.5 pl-6">
              <Select
                size="sm"
                label="Fan-out source type"
                className="w-full"
                value={step.for_each.artifact ? "artifact" : "files"}
                onChange={(source) =>
                  onChange({
                    for_each:
                      source === "artifact"
                        ? {
                            glob: "",
                            max: step.for_each!.max,
                            artifact: {
                              step: otherSteps[0]?.id ?? "",
                              pointer: "",
                            },
                          }
                        : {
                            glob: "*",
                            max: step.for_each!.max,
                            artifact: null,
                          },
                  })
                }
                options={[
                  { value: "files", label: "Matching files" },
                  {
                    value: "artifact",
                    label: "Upstream JSON array",
                    disabled: otherSteps.length === 0,
                  },
                ]}
              />
              {step.for_each.artifact ? (
                <>
                  <Select
                    size="sm"
                    label="Result containing the items"
                    className="w-full"
                    value={step.for_each.artifact.step}
                    onChange={(source) =>
                      onChange({
                        for_each: {
                          ...step.for_each!,
                          glob: "",
                          artifact: {
                            ...step.for_each!.artifact!,
                            step: source,
                          },
                        },
                      })
                    }
                    options={[
                      ...(!otherSteps.some(
                        ({ id }) => id === step.for_each!.artifact!.step,
                      )
                        ? [
                            {
                              value: step.for_each.artifact.step,
                              label: `${step.for_each.artifact.step} (unavailable)`,
                              disabled: true,
                            },
                          ]
                        : []),
                      ...otherSteps.map(({ id, label }) => ({
                        value: id,
                        label,
                      })),
                    ]}
                  />
                  <TextField
                    label="Fan-out JSON pointer"
                    hideLabel
                    inputClassName="font-mono"
                    value={step.for_each.artifact.pointer ?? ""}
                    onChange={(event) =>
                      onChange({
                        for_each: {
                          ...step.for_each!,
                          glob: "",
                          artifact: {
                            ...step.for_each!.artifact!,
                            pointer: event.target.value,
                          },
                        },
                      })
                    }
                    placeholder="JSON pointer, e.g. /findings"
                  />
                </>
              ) : (
                <TextField
                  label="Files to repeat this step over"
                  hideLabel
                  inputClassName="font-mono"
                  value={step.for_each.glob}
                  onChange={(event) =>
                    onChange({
                      for_each: {
                        ...step.for_each!,
                        glob: event.target.value,
                        artifact: null,
                      },
                    })
                  }
                  placeholder="glob, e.g. chapters/*.tex or **/*.py"
                />
              )}
              <Field label={step.for_each.artifact ? "Max items" : "Max files"}>
                {(field) => (
                  <NumberField
                    id={field.id}
                    className="w-24"
                    min={1}
                    value={step.for_each!.max}
                    onChange={(max) =>
                      onChange({ for_each: { ...step.for_each!, max } })
                    }
                  />
                )}
              </Field>
              <p className="text-ui-meta text-ink-muted">
                In the prompt, <code className="font-mono">{"{item}"}</code> is
                the current {step.for_each.artifact ? "item" : "file"}. Later
                steps read every result as{" "}
                <code className="font-mono">{"{step:" + step.id + "}"}</code>.
              </p>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

export default memo(AdvancedStepOptions);
