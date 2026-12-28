import { memo } from "react";
import { readsAttachments } from "../../lib/callsModel";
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
import Select from "../../ui/Select";
import { defaultStepContext, primaryPartsForMode } from "./stepContext";

function replaceArtifactSelector(
  include: ArtifactSelector[],
  matches: (selector: ArtifactSelector) => boolean,
  replacement: ArtifactSelector | null,
): ArtifactSelector[] {
  const next = include.filter((selector) => !matches(selector));
  if (replacement) next.push(replacement);
  return next;
}

function artifactContextSummary(step: StepConfig): string {
  const parts: string[] = [];
  for (const selector of step.context.include) {
    if (selector.kind === "primary")
      parts.push(`input ${selector.parts.length}`);
    if (selector.kind === "survey") parts.push("survey");
    if (selector.kind === "named_input") parts.push(selector.key);
    if (selector.kind === "step") {
      const labels = [
        selector.parts.includes("report") ? "report" : "",
        selector.parts.includes("files") ? "files" : "",
      ]
        .filter(Boolean)
        .join("+");
      parts.push(`${selector.step} ${labels}`);
    }
  }
  if (readsAttachments(step)) parts.push("optional documents");
  return parts.length ? parts.join(" · ") : "isolated";
}

function ArtifactContextEditor({
  step,
  otherSteps,
  defaultReportStepIds,
  namedInputs,
  inputMode,
  surveyEnabled,
  onChange,
}: {
  step: StepConfig;
  otherSteps: Array<Pick<StepConfig, "id" | "label">>;
  defaultReportStepIds: string[];
  namedInputs: InputSlot[];
  inputMode: string;
  surveyEnabled: boolean;
  onChange: (context: StepContext) => void;
}) {
  const include = step.context?.include ?? [];
  const primary = include.find(
    (selector): selector is Extract<ArtifactSelector, { kind: "primary" }> =>
      selector.kind === "primary",
  );
  const hasSurvey = include.some((selector) => selector.kind === "survey");
  const availablePrimary = primaryPartsForMode(inputMode);
  const summary = artifactContextSummary(step);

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
              ...(existing?.glob ? { glob: existing.glob } : {}),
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

  const checkboxClass = "rounded border-line-strong";
  return (
    <div className="space-y-2.5">
      <div>
        <div className="flex items-center justify-between gap-2">
          <label className="text-ui-label font-semibold text-ink-muted">
            What this step can read
          </label>
          <span
            className="text-ui-meta text-ink-muted truncate"
            title={summary}
          >
            {summary}
          </span>
        </div>
        <p className="text-ui-meta text-ink-muted mt-0.5 leading-relaxed">
          {step.phase === "parallel"
            ? "This step can read only the items you select. Parallel steps run independently and cannot read each other’s results."
            : "This step can read only the items you select. If you select another step’s result, it will wait for that step to finish."}
        </p>
      </div>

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
          Primary only
        </Button>
        {step.phase === "sequential" && (
          <Button size="sm" onClick={() => onChange(reportsOnly())}>
            Prior reports
          </Button>
        )}
        <Button size="sm" onClick={() => onChange({ include: [] })}>
          Isolated
        </Button>
      </div>

      <div className="rounded-md border border-line divide-y divide-line">
        <div className="p-2">
          <p className="text-ui-meta font-medium text-ink-muted mb-1">
            Primary input
          </p>
          {availablePrimary.length ? (
            <div className="flex flex-wrap gap-x-3 gap-y-1">
              {(
                [
                  ["text", "Readable text"],
                  ["structure", "Document structure"],
                  ["visuals", "Pages & figures"],
                  ["source", "Original source"],
                ] as Array<[PrimaryArtifactPart, string]>
              )
                .filter(([part]) => availablePrimary.includes(part))
                .map(([part, label]) => (
                  <label
                    key={part}
                    className="flex items-center gap-1 text-ui-label text-ink-muted"
                  >
                    <input
                      type="checkbox"
                      className={checkboxClass}
                      checked={primary?.parts.includes(part) ?? false}
                      onChange={(event) =>
                        setPrimaryPart(part, event.target.checked)
                      }
                    />
                    {label}
                  </label>
                ))}
            </div>
          ) : (
            <p className="text-ui-meta text-ink-muted">
              This review has no primary input.
            </p>
          )}
        </div>

        {step.kind !== "analyzer" && (
          <div className="p-2">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span className="text-ui-label text-ink-muted">
                Optional documents
              </span>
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

        <label className="flex items-center gap-2 p-2 text-ui-label text-ink-muted">
          <input
            type="checkbox"
            className={checkboxClass}
            checked={hasSurvey}
            disabled={!surveyEnabled}
            onChange={(event) => setSurvey(event.target.checked)}
          />
          Document overview JSON
          {!surveyEnabled && (
            <span className="text-ink-muted">(disabled for this review)</span>
          )}
        </label>

        {namedInputs.map((slot) => {
          const selector = include.find(
            (
              item,
            ): item is Extract<ArtifactSelector, { kind: "named_input" }> =>
              item.kind === "named_input" && item.key === slot.key,
          );
          return (
            <div key={slot.key} className="p-2">
              <p className="text-ui-meta font-medium text-ink-muted mb-1">
                {slot.label || slot.key}{" "}
                <span className="font-mono text-ink-muted">({slot.key})</span>
              </p>
              <div className="flex gap-3">
                {(
                  [
                    ["text", "Extracted text"],
                    ["source", "Original source"],
                  ] as Array<[NamedInputArtifactPart, string]>
                ).map(([part, label]) => (
                  <label
                    key={part}
                    className="flex items-center gap-1 text-ui-label text-ink-muted"
                  >
                    <input
                      type="checkbox"
                      className={checkboxClass}
                      checked={selector?.parts.includes(part) ?? false}
                      onChange={(event) =>
                        setNamedPart(slot.key, part, event.target.checked)
                      }
                    />
                    {label}
                  </label>
                ))}
              </div>
            </div>
          );
        })}

        {step.phase === "parallel" && otherSteps.length > 0 && (
          <p className="p-2 text-ui-meta text-ink-muted">
            Step reports and supporting files become selectable only in
            Sequential steps.
          </p>
        )}

        {step.phase === "sequential" &&
          otherSteps.map((producer) => {
            const selector = include.find(
              (item): item is Extract<ArtifactSelector, { kind: "step" }> =>
                item.kind === "step" && item.step === producer.id,
            );
            return (
              <div key={producer.id} className="p-2">
                <div className="flex items-center justify-between gap-2">
                  <p className="text-ui-meta font-medium text-ink-muted truncate">
                    {producer.label}{" "}
                    <span className="font-mono text-ink-muted">
                      ({producer.id})
                    </span>
                  </p>
                  <div className="flex gap-3 shrink-0">
                    {(
                      [
                        ["report", "Report"],
                        ["files", "Files"],
                      ] as Array<[StepArtifactPart, string]>
                    ).map(([part, label]) => (
                      <label
                        key={part}
                        className="flex items-center gap-1 text-ui-label text-ink-muted"
                      >
                        <input
                          type="checkbox"
                          className={checkboxClass}
                          checked={selector?.parts.includes(part) ?? false}
                          onChange={(event) =>
                            setStepPart(producer.id, part, event.target.checked)
                          }
                        />
                        {label}
                      </label>
                    ))}
                  </div>
                </div>
                {selector?.parts.includes("files") && (
                  <input
                    type="text"
                    aria-label={`File filter for ${producer.label}`}
                    value={selector.glob ?? ""}
                    onChange={(event) =>
                      setStepGlob(producer.id, event.target.value)
                    }
                    placeholder="All files, or filter with a glob such as **/*.csv"
                    className="mt-1.5 w-full py-1 px-2 border border-line-control rounded text-ui-label font-mono text-ink bg-raised"
                  />
                )}
              </div>
            );
          })}
      </div>
    </div>
  );
}

// Artifact access is the core dataflow control. Conditions, output contracts,
// and fan-out remain advanced execution rules in the same compact panel.

/** Schema that makes a step emit a list of issues, enabling the Issues table +
 *  annotations in the report view (Release 1.4). Pair it with the issues
 *  synthesis prompt. */

export default memo(ArtifactContextEditor);
