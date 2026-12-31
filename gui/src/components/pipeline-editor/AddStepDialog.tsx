import { useEffect, useRef, useState, type ReactNode } from "react";
import { reviewStages, type ReviewStage } from "../../lib/reviewStages";
import type { AutoReviewCatalogRole } from "../../lib/reviewCatalogTypes";
import type { Phase } from "../../lib/workflowTypes";
import { workbenchErrorMessage } from "../../lib/workbenchError";
import useTabList from "../../hooks/useTabList";
import Button from "../../ui/Button";
import Dialog from "../../ui/Dialog";
import Notice from "../../ui/Notice";
import Radio from "../../ui/Radio";
import Tabs from "../../ui/Tabs";
import TextField from "../../ui/TextField";
import { MAX_STEP_LABEL_CHARS } from "./editorState";
import AnalyzerChoice, { type AnalyzerSelection } from "./AnalyzerChoice";
import SpecialistCatalogList, {
  SpecialistCatalogControls,
  useSpecialistCatalog,
} from "./SpecialistCatalog";

export type StepContextPreset =
  "standard" | "input" | "prior_reports" | "isolated";

export interface AddStepDraft {
  mode: "guided" | "adaptive" | "blank" | "check";
  label: string;
  instructions: string;
  phase: Phase;
  contextPreset: StepContextPreset;
  output: "report" | "issues" | ReviewStage;
  templateId?: string;
  /** For `check`: the Pipeline check and whether it may use the network. */
  analyzer?: AnalyzerSelection;
}

const METHODS: Array<{ value: AddStepDraft["mode"]; label: string }> = [
  { value: "guided", label: "Guided setup" },
  { value: "adaptive", label: "Specialist" },
  { value: "blank", label: "Blank step" },
  { value: "check", label: "Pipeline check" },
];

/** One question with a sentence under each answer. */
function Choices<T extends string>({
  legend,
  name,
  value,
  options,
  onChange,
}: {
  legend: string;
  name: string;
  value: T;
  options: Array<{
    value: T;
    title: string;
    description: ReactNode;
    disabled?: boolean;
  }>;
  onChange: (value: T) => void;
}) {
  return (
    <fieldset>
      <legend className="ui-field-label mb-2">{legend}</legend>
      <div className="grid gap-x-6 gap-y-2.5 sm:grid-cols-2">
        {options.map((option) => (
          <Radio<T>
            key={option.value}
            name={name}
            value={option.value}
            checked={value === option.value}
            disabled={option.disabled}
            label={option.title}
            description={option.description}
            onChange={onChange}
          />
        ))}
      </div>
    </fieldset>
  );
}

function AddStepDialog({
  onCreate,
  onCancel,
}: {
  onCreate: (draft: AddStepDraft) => void | Promise<void>;
  onCancel: () => void;
}) {
  const [mode, setMode] = useState<AddStepDraft["mode"]>("guided");
  const [label, setLabel] = useState("");
  const [instructions, setInstructions] = useState("");
  const [phase, setPhase] = useState<Phase>("parallel");
  const [contextPreset, setContextPreset] =
    useState<StepContextPreset>("standard");
  const [output, setOutput] = useState<AddStepDraft["output"]>("report");
  const [specialist, setSpecialist] = useState<AutoReviewCatalogRole | null>(
    null,
  );
  const specialists = useSpecialistCatalog({
    discipline: "economics",
    active: mode === "adaptive",
  });
  const [submitting, setSubmitting] = useState(false);
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [analyzer, setAnalyzer] = useState<AnalyzerSelection | null>(null);
  const search = useRef<HTMLInputElement>(null);
  // Choosing Specialist moves to its search, so arrow keys only move between
  // the tabs and Enter or Space opens one.
  const tabs = useTabList(
    METHODS.map((method) => method.value),
    mode,
    setMode,
    "manual",
  );

  useEffect(() => {
    if (mode !== "adaptive") return;
    const timer = window.setTimeout(() => search.current?.focus(), 0);
    return () => window.clearTimeout(timer);
  }, [mode]);

  const choosePhase = (next: Phase) => {
    setPhase(next);
    if (
      next === "parallel" &&
      (output === "checked-findings" || output === "ranked-findings")
    )
      setOutput("report");
    if (next === "parallel" && contextPreset === "prior_reports") {
      setContextPreset("standard");
    }
  };
  const canCreate =
    mode === "adaptive"
      ? !!specialist
      : mode === "check"
        ? !!analyzer
        : !!label.trim() && (mode === "blank" || !!instructions.trim());

  const submit = async () => {
    if (!canCreate || submitting) return;
    setSubmitting(true);
    setSubmitError(null);
    try {
      await onCreate({
        mode,
        label: mode === "adaptive" ? (specialist?.label ?? "") : label.trim(),
        instructions: instructions.trim(),
        phase: mode === "adaptive" ? "parallel" : phase,
        contextPreset,
        output,
        templateId: mode === "adaptive" ? specialist?.id : undefined,
        analyzer: mode === "check" ? (analyzer ?? undefined) : undefined,
      });
    } catch (caught) {
      setSubmitError(workbenchErrorMessage(caught));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Dialog
      open
      onClose={onCancel}
      closeOnBackdrop
      size="lg"
      title="Add step"
      toolbar={
        <div className="space-y-3">
          <Tabs
            label="Add step method"
            value={mode}
            tabs={METHODS}
            list={tabs}
            className="border-b-0 py-0"
          />
          {mode === "adaptive" && (
            <SpecialistCatalogControls state={specialists} searchRef={search} />
          )}
        </div>
      }
      footer={
        <>
          {submitError && (
            <Notice tone="error" role="alert" className="w-full">
              Couldn’t add this step. {submitError}
            </Notice>
          )}
          <Button onClick={onCancel}>Cancel</Button>
          <Button
            variant="primary"
            disabled={!canCreate || submitting}
            onClick={() => void submit()}
          >
            {mode === "adaptive"
              ? submitting
                ? "Copying…"
                : "Copy step"
              : submitting
                ? "Creating…"
                : "Create step"}
          </Button>
        </>
      }
    >
      <div {...tabs.panelProps(mode)} className="outline-none">
        {mode === "check" ? (
          <AnalyzerChoice value={analyzer} onChange={setAnalyzer} />
        ) : mode === "adaptive" ? (
          <SpecialistCatalogList
            state={specialists}
            choice={{
              selectedId: specialist?.id ?? "",
              onSelect: setSpecialist,
            }}
          />
        ) : (
          <div className="space-y-5">
            <TextField
              label="Step name"
              data-autofocus
              maxLength={MAX_STEP_LABEL_CHARS}
              value={label}
              onChange={(event) => setLabel(event.target.value)}
              placeholder="e.g. Check identification strategy"
            />
            {mode === "guided" && (
              <TextField
                label="What should this step do?"
                multiline
                value={instructions}
                onChange={(event) => setInstructions(event.target.value)}
                rows={4}
                placeholder="Describe the judgment or analysis you want from the model."
              />
            )}
            <Choices<Phase>
              legend="When can it run?"
              name="new-step-phase"
              value={phase}
              onChange={choosePhase}
              options={[
                {
                  value: "parallel",
                  title: "Independently",
                  description:
                    "Runs alongside other steps and cannot read their results.",
                },
                {
                  value: "sequential",
                  title: "After earlier steps",
                  description:
                    "Can wait for earlier steps and read their reports or files.",
                },
              ]}
            />
            {mode === "guided" && (
              <>
                {output === "checked-findings" ||
                output === "ranked-findings" ? (
                  <p className="text-ui-meta text-ink-muted">
                    {output === "checked-findings"
                      ? "Uses the primary input, any optional documents and earlier review comments."
                      : "Uses the most recent checked findings."}
                  </p>
                ) : (
                  <Choices<StepContextPreset>
                    legend="What should it receive?"
                    name="new-step-context"
                    value={contextPreset}
                    onChange={setContextPreset}
                    options={[
                      {
                        value: "standard",
                        title: "Recommended context",
                        description:
                          phase === "parallel"
                            ? "Primary input, any optional documents and the document overview."
                            : "Earlier reports and document overview.",
                      },
                      {
                        value: "input",
                        title: "Primary input only",
                        description:
                          "Leaves out optional documents and the document overview.",
                      },
                      {
                        value: "prior_reports",
                        title: "Earlier reports only",
                        description: "For a step that runs after earlier ones.",
                        disabled: phase === "parallel",
                      },
                      {
                        value: "isolated",
                        title: "No review files",
                        description: "Runs from the prompt alone.",
                      },
                    ]}
                  />
                )}
                <Choices<AddStepDraft["output"]>
                  legend="What should it produce?"
                  name="new-step-output"
                  value={output}
                  onChange={setOutput}
                  options={[
                    {
                      value: "report",
                      title: "Markdown report",
                      description: "A readable analysis for the final report.",
                    },
                    {
                      value: "issues",
                      title: "Structured issues",
                      description: "Findings for the Findings table.",
                    },
                    ...(Object.keys(reviewStages) as ReviewStage[])
                      .filter(
                        (key) =>
                          phase === "sequential" || key === "review-comments",
                      )
                      .map((key) => ({ value: key, ...reviewStages[key] })),
                  ]}
                />
              </>
            )}
          </div>
        )}
      </div>
    </Dialog>
  );
}

export default AddStepDialog;
