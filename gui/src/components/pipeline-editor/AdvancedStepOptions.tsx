import { memo, useState } from "react";
import useDraftText from "../../hooks/useDraftText";
import type { InputSlot, StepConfig } from "../../lib/workflowTypes";
import Select from "../../ui/Select";
import ArtifactContextEditor from "./ArtifactContextEditor";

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
  className,
  onCommit,
}: {
  label: string;
  placeholder: string;
  value: unknown;
  className: string;
  onCommit: (value: unknown) => void;
}) {
  const draft = useDraftText(surveyValueText(value), (text) =>
    onCommit(parseSurveyValue(text)),
  );
  return (
    <input
      type="text"
      aria-label={label}
      placeholder={placeholder}
      className={className}
      {...draft}
    />
  );
}

function MaxItemsField({
  value,
  className,
  onCommit,
}: {
  value: number;
  className: string;
  onCommit: (value: number) => void;
}) {
  const draft = useDraftText(String(value), (text) => {
    const parsed = parseInt(text, 10);
    if (!Number.isNaN(parsed)) onCommit(Math.max(1, parsed));
  });
  return (
    <input
      type="number"
      aria-label="Maximum items"
      min={1}
      className={className}
      {...draft}
    />
  );
}

function AdvancedStepOptions({
  step,
  otherSteps,
  defaultReportStepIds,
  namedInputs,
  inputMode,
  surveyEnabled,
  conditionStepIds,
  section = "all",
  modelFields = true,
  onChange,
}: {
  step: StepConfig;
  otherSteps: Array<Pick<StepConfig, "id" | "label">>;
  defaultReportStepIds: string[];
  namedInputs: InputSlot[];
  inputMode: string;
  surveyEnabled: boolean;
  conditionStepIds: string[];
  section?: "all" | "inputs" | "execution";
  /** False for steps that make no model call (pipeline checks): the backend
   *  rejects system instructions and fan-out on them. A value already set
   *  stays visible so it can be cleared. */
  modelFields?: boolean;
  onChange: (patch: Partial<StepConfig>) => void;
}) {
  const hasAny = !!(
    step.system_prompt ||
    step.context.include.length ||
    step.context.attachments != null ||
    step.after?.length ||
    step.run_if ||
    step.for_each
  );
  const [open, setOpen] = useState(section !== "all" || !!step.run_if);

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
  const stepLabel = (id: string) =>
    otherSteps.find((candidate) => candidate.id === id)?.label ?? id;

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

  const inputClass =
    "w-full py-1 px-2 border border-line-strong rounded text-xs font-mono text-ink bg-raised";

  return (
    <div>
      {section === "all" && (
        <button
          type="button"
          onClick={() => setOpen(!open)}
          className="text-ui-label text-ink-muted hover:text-ink flex items-center gap-1"
        >
          <span>{open ? "▾" : "▸"}</span>
          <span>Files, inputs & run conditions</span>
          {hasAny && !open && (
            <span className="text-ui-meta text-ink-muted ml-1">set</span>
          )}
        </button>
      )}
      {open && (
        <div
          className={
            section === "all"
              ? "mt-2 space-y-3 pl-3 border-l-2 border-line"
              : "space-y-4"
          }
        >
          {section !== "execution" && (
            <ArtifactContextEditor
              step={step}
              otherSteps={otherSteps}
              defaultReportStepIds={defaultReportStepIds}
              namedInputs={namedInputs}
              inputMode={inputMode}
              surveyEnabled={surveyEnabled}
              onChange={(context) => onChange({ context })}
            />
          )}

          {section !== "inputs" && (
            <>
              {(modelFields || !!step.system_prompt) && (
                <div>
                  <label
                    className="block text-ui-label font-medium mb-1"
                    htmlFor={`system-prompt-${step.id}`}
                  >
                    Reviewer instructions
                  </label>
                  <textarea
                    id={`system-prompt-${step.id}`}
                    rows={5}
                    className={inputClass}
                    value={step.system_prompt ?? ""}
                    onChange={(event) =>
                      onChange({ system_prompt: event.target.value })
                    }
                    placeholder="Optional role, evidence standards, and writing instructions"
                  />
                  <p className="mt-1 text-ui-meta text-ink-muted">
                    Trusted instructions supplied separately from the task.
                    Codex App Server uses developer instructions. Text is
                    literal; variables are not expanded.
                  </p>
                </div>
              )}

              {/* Order-only dependencies */}
              <div>
                <label className="block text-ui-label font-medium text-ink-muted mb-0.5">
                  Wait for (order only)
                </label>
                <p className="text-ui-meta text-ink-muted mb-1">
                  Wait for selected steps to finish without giving this step
                  access to their files.
                </p>
                {otherSteps.length ? (
                  <div className="flex flex-wrap gap-1">
                    {otherSteps.map((producer) => {
                      const checked = (step.after ?? []).includes(producer.id);
                      return (
                        <label
                          key={producer.id}
                          className={`flex items-center gap-1 text-ui-label px-2 py-1 rounded-md border cursor-pointer ${
                            checked
                              ? "border-line-strong bg-sunken text-ink"
                              : "border-line text-ink-muted"
                          }`}
                        >
                          <input
                            type="checkbox"
                            checked={checked}
                            onChange={(event) =>
                              onChange({
                                after: event.target.checked
                                  ? [...(step.after ?? []), producer.id]
                                  : (step.after ?? []).filter(
                                      (id) => id !== producer.id,
                                    ),
                              })
                            }
                            className="rounded border-line-strong"
                          />
                          {producer.label}
                        </label>
                      );
                    })}
                  </div>
                ) : (
                  <p className="text-ui-meta text-ink-muted">No other steps.</p>
                )}
              </div>

              {/* run_if condition */}
              <div>
                <label className="block text-ui-label font-medium text-ink-muted mb-0.5">
                  Run only if…
                </label>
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
                      label: "An upstream step's output matches a pattern",
                      disabled: conditionStepIds.length === 0,
                    },
                    {
                      value: "survey_path",
                      label: "The document overview JSON matches",
                    },
                  ]}
                />
                {cond?.kind === "output_matches" && (
                  <div className="mt-1.5 space-y-1.5">
                    <p className="text-ui-meta italic text-ink-muted">
                      Runs only when the report from “{stepLabel(cond.step)}”{" "}
                      {cond.negate ? "does not " : ""}
                      {textMode
                        ? cond.pattern
                          ? `contain${cond.negate ? "" : "s"} “${unescapeRegex(cond.pattern)}”`
                          : "contains the text below"
                        : `match${cond.negate ? "" : "es"} the pattern /${cond.pattern}/`}
                      .
                    </p>
                    <Select
                      size="sm"
                      label="Condition source step"
                      className="w-full"
                      value={cond.step}
                      onChange={(id) =>
                        onChange({ run_if: { ...cond, step: id } })
                      }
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
                    <div className="flex gap-1.5">
                      <Select
                        size="sm"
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
                                pattern: escapeRegex(
                                  unescapeRegex(cond.pattern),
                                ),
                              },
                            });
                          }
                        }}
                        options={[
                          { value: "text", label: "contains the text" },
                          {
                            value: "pattern",
                            label: "matches the pattern (regex)",
                          },
                        ]}
                      />
                      <input
                        type="text"
                        aria-label={
                          textMode
                            ? "Condition text"
                            : "Condition regular expression"
                        }
                        value={
                          textMode ? unescapeRegex(cond.pattern) : cond.pattern
                        }
                        onChange={(e) =>
                          onChange({
                            run_if: {
                              ...cond,
                              pattern: textMode
                                ? escapeRegex(e.target.value)
                                : e.target.value,
                            },
                          })
                        }
                        placeholder={
                          textMode
                            ? "e.g. major revision"
                            : "regular expression, e.g. major revision|reject"
                        }
                        className={inputClass}
                      />
                    </div>
                    <label className="flex items-center gap-1.5 text-ui-label text-ink-muted">
                      <input
                        type="checkbox"
                        checked={!!cond.negate}
                        onChange={(e) =>
                          onChange({
                            run_if: { ...cond, negate: e.target.checked },
                          })
                        }
                      />
                      Invert (run when it does NOT match)
                    </label>
                  </div>
                )}
                {cond?.kind === "survey_path" && (
                  <div className="mt-1.5 space-y-1.5">
                    <input
                      type="text"
                      aria-label="Survey JSON pointer"
                      value={cond.pointer}
                      onChange={(e) =>
                        onChange({
                          run_if: { ...cond, pointer: e.target.value },
                        })
                      }
                      placeholder="JSON pointer, e.g. /metadata/paper_type"
                      className={inputClass}
                    />
                    <SurveyValueField
                      label="Survey value to equal"
                      value={cond.equals}
                      onCommit={(value) => {
                        if (value === undefined) {
                          const { equals: _drop, ...rest } = cond;
                          onChange({ run_if: { ...rest, exists: true } });
                          return;
                        }
                        onChange({
                          run_if: {
                            kind: "survey_path",
                            pointer: cond.pointer,
                            equals: value,
                          },
                        });
                      }}
                      placeholder='equals (optional), e.g. "empirical" or true'
                      className={inputClass}
                    />
                    <SurveyValueField
                      label="Survey array value to contain"
                      value={cond.contains}
                      onCommit={(value) => {
                        if (value === undefined) {
                          const { contains: _drop, ...rest } = cond;
                          onChange({ run_if: { ...rest, exists: true } });
                          return;
                        }
                        onChange({
                          run_if: {
                            kind: "survey_path",
                            pointer: cond.pointer,
                            contains: value,
                          },
                        });
                      }}
                      placeholder='array contains (optional), e.g. "formal_proofs"'
                      className={inputClass}
                    />
                    <p className="text-ui-meta text-ink-muted">
                      Set either an exact value or an array member. Leave both
                      blank to require only that the pointer exists.
                    </p>
                  </div>
                )}
              </div>

              {/* Fan-out (map) */}
              {(modelFields || !!step.for_each) && (
                <div>
                  <label className="flex items-center gap-1.5 text-ui-label font-medium text-ink-muted mb-1">
                    <input
                      type="checkbox"
                      checked={!!step.for_each}
                      disabled={step.phase === "sequential" && !step.for_each}
                      onChange={(e) =>
                        onChange({
                          for_each: e.target.checked
                            ? { glob: "*", max: 20 }
                            : null,
                        })
                      }
                    />
                    Run once for each item
                  </label>
                  {step.phase === "sequential" && (
                    <p className="pl-4 text-ui-meta text-ink-muted">
                      Only a step that runs independently can repeat for each
                      item.
                    </p>
                  )}
                  {step.for_each && (
                    <div className="space-y-1.5 pl-4">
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
                                ({ id }) =>
                                  id === step.for_each!.artifact!.step,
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
                          <input
                            type="text"
                            aria-label="Fan-out JSON pointer"
                            value={step.for_each.artifact.pointer ?? ""}
                            onChange={(e) =>
                              onChange({
                                for_each: {
                                  ...step.for_each!,
                                  glob: "",
                                  artifact: {
                                    ...step.for_each!.artifact!,
                                    pointer: e.target.value,
                                  },
                                },
                              })
                            }
                            placeholder="JSON pointer, e.g. /findings"
                            className={inputClass}
                          />
                        </>
                      ) : (
                        <input
                          type="text"
                          aria-label="Files to repeat this step over"
                          value={step.for_each.glob}
                          onChange={(e) =>
                            onChange({
                              for_each: {
                                ...step.for_each!,
                                glob: e.target.value,
                                artifact: null,
                              },
                            })
                          }
                          placeholder="glob, e.g. chapters/*.tex or **/*.py"
                          className={inputClass}
                        />
                      )}
                      <label className="flex items-center gap-2 text-ui-label text-ink-muted">
                        {step.for_each.artifact ? "Max items" : "Max files"}
                        <MaxItemsField
                          value={step.for_each.max}
                          onCommit={(max) =>
                            onChange({ for_each: { ...step.for_each!, max } })
                          }
                          className={`${inputClass} w-20`}
                        />
                      </label>
                      <p className="text-ui-meta text-ink-muted">
                        Bind <code className="font-mono">{"{item}"}</code> in
                        the prompt to each{" "}
                        {step.for_each.artifact ? "array item" : "file"}.
                        Outputs are merged (enable merge) or read together
                        downstream via{" "}
                        <code className="font-mono">
                          {"{step:" + step.id + "}"}
                        </code>
                        .
                      </p>
                    </div>
                  )}
                </div>
              )}
            </>
          )}
        </div>
      )}
    </div>
  );
}

// --- Agent selector ---

export default memo(AdvancedStepOptions);
