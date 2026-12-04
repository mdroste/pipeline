import { memo, useEffect, useRef, useState } from "react";
import type { WorkflowLintWarning } from "../../lib/pipelineHelpers";
import type { KeyboardEvent, ReactNode } from "react";
import type {
  MergeConfig,
  PipelineConfig,
  Phase,
  StepConfig,
  VarSpec,
} from "../../lib/workflowTypes";
import type { ModelCatalog } from "../../lib/reviewModelTypes";
import type { Settings } from "../../lib/settingsTypes";
import { ADAPTIVE_REVIEW_PROFILE_IDS } from "../../lib/autoReview";
import {
  defaultMergeAgent,
  defaultParallelAgents,
  defaultSequentialAgent,
  PROVIDER_LABELS,
  type Provider,
} from "../../lib/providers";

const providerNames = (agents: string[]) =>
  agents
    .map((agent) => PROVIDER_LABELS[agent as Provider] ?? agent)
    .join(" + ");
import Button from "../../ui/Button";
import PromptEditor from "../PromptEditor";
import AdvancedStepOptions from "./AdvancedStepOptions";
import AnalyzerStepPanel from "./AnalyzerStepPanel";
import AgentChips from "./AgentChips";
import { MAX_STEP_LABEL_CHARS } from "./editorState";
import ModelOverrides from "./ModelOverrides";
import { describeStep } from "./stepSummary";
import {
  MemoizedCalibrateSection as CalibrateSection,
  MemoizedVariablesEditor as VariablesEditor,
} from "./ProfileSettingsEditors";

export const MergeEditorPanel = memo(function MergeEditorPanel({
  merge,
  settings = null,
  onChange,
}: {
  merge: MergeConfig;
  settings?: Settings | null;
  onChange: (patch: Partial<MergeConfig>) => void;
}) {
  return (
    <div className="flex-1 flex flex-col min-h-0">
      <div className="p-4 border-b border-gray-200 dark:border-gray-700 space-y-3">
        <div className="flex items-center gap-3">
          <button
            type="button"
            role="switch"
            aria-label="Cross-agent merge"
            aria-checked={merge.enabled}
            onClick={() => onChange({ enabled: !merge.enabled })}
            className={`w-8 h-5 rounded-full relative transition-colors shrink-0 ${
              merge.enabled
                ? "bg-inverse dark:bg-neutral-200"
                : "bg-gray-300 dark:bg-gray-600"
            }`}
          >
            <div
              className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform dark:bg-neutral-900 ${
                merge.enabled ? "translate-x-3.5" : "translate-x-0.5"
              }`}
            />
          </button>
          <span className="text-sm font-medium text-gray-800 dark:text-gray-200">
            Cross-agent merge {merge.enabled ? "enabled" : "disabled"}
          </span>
        </div>
        <p className="text-xs text-gray-500 dark:text-gray-400 leading-relaxed">
          When several models run the same step, combine their responses into
          one report.
        </p>
        <AgentChips
          agents={merge.agents ?? []}
          inherited={
            settings
              ? `Settings → Combine results: ${providerNames([defaultMergeAgent(settings)])}`
              : undefined
          }
          onChange={(agents) => onChange({ agents })}
        />
      </div>
      <div className="flex-1 min-h-0 p-4">
        <PromptEditor
          value={merge.prompt}
          onChange={(prompt) => onChange({ prompt })}
          context={{ kind: "merge" }}
          ariaLabel="Cross-agent merge prompt"
        />
      </div>
    </div>
  );
});

export function PipelineSettingsEditorPanel({
  config,
  activeProfile,
  onContextCacheChange,
  onVariablesChange,
  onCalibrationAppend,
  onResetParallelTemplate,
  onParallelTemplateChange,
}: {
  config: PipelineConfig;
  activeProfile: string;
  onContextCacheChange: (enabled: boolean) => void;
  onVariablesChange: (variables: VarSpec[]) => void;
  onCalibrationAppend: (stepId: string, text: string) => void;
  onResetParallelTemplate: (source: "generic" | "paper") => void;
  onParallelTemplateChange: (template: string) => void;
}) {
  return (
    <div className="flex-1 flex flex-col min-h-0 overflow-y-auto">
      <div className="p-4 space-y-5">
        <div>
          <h3 className="text-sm font-semibold text-gray-800 dark:text-gray-200 mb-1">
            Review settings
          </h3>
          <p className="text-xs text-gray-500 dark:text-gray-400">
            Settings that apply to all steps in this review.
          </p>
        </div>

        <div className="flex items-start gap-3">
          <button
            type="button"
            role="switch"
            aria-label="Reuse shared input context"
            aria-checked={config.context_cache?.enabled ?? false}
            onClick={() =>
              onContextCacheChange(!(config.context_cache?.enabled ?? false))
            }
            className={`w-8 h-5 rounded-full relative transition-colors shrink-0 mt-0.5 ${
              config.context_cache?.enabled
                ? "bg-inverse dark:bg-neutral-200"
                : "bg-gray-300 dark:bg-gray-600"
            }`}
          >
            <div
              className={`absolute top-0.5 w-4 h-4 rounded-full bg-white shadow transition-transform dark:bg-neutral-900 ${
                config.context_cache?.enabled
                  ? "translate-x-3.5"
                  : "translate-x-0.5"
              }`}
            />
          </button>
          <div>
            <div className="flex items-center gap-2">
              <span className="text-sm font-medium text-gray-800 dark:text-gray-200">
                Reuse shared input context
              </span>
              <span className="rounded bg-blue-50 px-1.5 py-0.5 text-ui-meta font-medium text-blue-600 dark:bg-blue-950/50 dark:text-blue-300">
                {ADAPTIVE_REVIEW_PROFILE_IDS.includes(activeProfile)
                  ? "Built-in default"
                  : "Optional"}
              </span>
            </div>
            <p className="text-xs text-gray-500 dark:text-gray-400 mt-0.5">
              Prepare the document text and document bundle preparation once for
              all review steps. Supported providers reuse this material to
              reduce repeated processing. Paper Review and Slide Review enable
              this by default; other providers process each call normally.
            </p>
            {config.context_cache?.enabled && (
              <p className="text-ui-meta text-success mt-1">
                Enabled for this review. Cache reads and writes will appear in
                token usage.
              </p>
            )}
          </div>
        </div>

        <VariablesEditor
          variables={config.variables ?? []}
          onChange={onVariablesChange}
        />
        <CalibrateSection onAppend={onCalibrationAppend} />

        <div>
          <div className="flex items-center justify-between mb-1.5">
            <label className="text-sm font-medium text-gray-700 dark:text-gray-300">
              Parallel step context template
            </label>
            <div className="flex items-center gap-3">
              <button
                type="button"
                onClick={() => onResetParallelTemplate("generic")}
                className="text-ui-label text-gray-600 hover:text-gray-900 dark:text-gray-400 dark:hover:text-gray-100 transition-colors"
                title="Include the document bundle preparation, step instructions, and file path."
              >
                Reset to generic
              </button>
              <button
                type="button"
                onClick={() => onResetParallelTemplate("paper")}
                className="text-ui-label text-gray-600 hover:text-gray-900 dark:text-gray-400 dark:hover:text-gray-100 transition-colors"
                title="Give reviewers the paper type, guidance on figures, and instructions for identifying problems."
              >
                Reset to paper review
              </button>
            </div>
          </div>
          <p className="text-xs text-gray-500 dark:text-gray-400 mb-2">
            Wraps each parallel step's prompt. Controls what context the LLM
            receives.
          </p>
          <PromptEditor
            value={config.parallel_context_template}
            onChange={onParallelTemplateChange}
            context={{ kind: "parallel_template" }}
            ariaLabel="Parallel step context template"
            rows={16}
            fillHeight={false}
          />
        </div>
      </div>
    </div>
  );
}

export const StepEditorPanel = memo(function StepEditorPanel({
  onOpenAdvanced,
  controls,
  warningTarget,
  onWarningHandled,
  step,
  config,
  settings,
  catalogs,
  conditionStepIds,
  advanced,
  onUpdate,
  onPhaseChange,
  onOutputRoleChange,
}: {
  controls: ReactNode;
  onOpenAdvanced: (destination: "model" | "schema") => void;
  warningTarget?: (WorkflowLintWarning & { request: number }) | null;
  /** Called once the warned field has been shown, so the request does not
   *  replay on later visits to the step or clicks on its tab. */
  onWarningHandled?: (request: number) => void;
  step: StepConfig;
  config: PipelineConfig;
  settings: Settings | null;
  catalogs: Record<string, ModelCatalog>;
  conditionStepIds: string[];
  advanced: boolean;
  onUpdate: (id: string, patch: Partial<StepConfig>) => void;
  onPhaseChange: (id: string, phase: Phase) => void;
  onOutputRoleChange: (
    id: string,
    role: "primary_step" | "findings_step",
    enabled: boolean,
  ) => void;
}) {
  const [activeTab, setActiveTab] = useState<
    "prompt" | "inputs" | "execution" | "model"
  >("prompt");
  useEffect(() => setActiveTab("prompt"), [step.id]);
  const panel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (warningTarget?.stepId === step.id)
      setActiveTab(warningTarget.field === "prompt" ? "prompt" : "execution");
  }, [step.id, warningTarget]);
  useEffect(() => {
    if (warningTarget?.stepId !== step.id) return;
    const tab = warningTarget.field === "prompt" ? "prompt" : "execution";
    if (activeTab !== tab) return;
    const selector =
      warningTarget.field === "prompt"
        ? "textarea"
        : warningTarget.field === "condition"
          ? '[aria-label="Run condition"]'
          : '[aria-label="Fan-out source type"]';
    const field = panel.current?.querySelector<HTMLElement>(selector);
    field?.focus();
    field?.scrollIntoView?.({ block: "nearest" });
    onWarningHandled?.(warningTarget.request);
  }, [activeTab, step.id, warningTarget, onWarningHandled]);

  const otherSteps = config.steps
    .filter((candidate) => candidate.enabled && candidate.id !== step.id)
    .map(({ id, label }) => ({ id, label }));
  const defaultReportStepIds = config.steps
    .slice(
      0,
      config.steps.findIndex((candidate) => candidate.id === step.id),
    )
    .filter((candidate) => candidate.enabled)
    .map((candidate) => candidate.id);
  const summary = describeStep(step, config);
  const tabs: Array<["prompt" | "inputs" | "execution" | "model", string]> =
    advanced
      ? [
          ["prompt", "Prompt"],
          ["inputs", "Inputs & dependencies"],
          ["execution", "When it runs"],
          ["model", "Model & agents"],
        ]
      : [
          ["prompt", "Prompt"],
          ["inputs", "Inputs"],
          ["execution", "When it runs"],
        ];

  useEffect(() => {
    if (!advanced && activeTab === "model") {
      setActiveTab("prompt");
    }
  }, [activeTab, advanced]);

  const handleTabKeyDown = (
    event: KeyboardEvent<HTMLButtonElement>,
    current: (typeof tabs)[number][0],
  ) => {
    const index = tabs.findIndex(([id]) => id === current);
    let next = index;
    if (event.key === "ArrowRight") next = (index + 1) % tabs.length;
    else if (event.key === "ArrowLeft")
      next = (index - 1 + tabs.length) % tabs.length;
    else if (event.key === "Home") next = 0;
    else if (event.key === "End") next = tabs.length - 1;
    else return;
    event.preventDefault();
    const id = tabs[next][0];
    setActiveTab(id);
    document.getElementById(`step-tab-${id}`)?.focus();
  };

  if (step.kind === "analyzer") {
    return (
      <div ref={panel} className="flex-1 min-h-0 overflow-y-auto">
        <div className="flex justify-end px-5 pt-4">{controls}</div>
        <AnalyzerStepPanel
          step={step}
          config={config}
          onUpdate={onUpdate}
          onPhaseChange={onPhaseChange}
          onOutputRoleChange={onOutputRoleChange}
        />
        <AdvancedStepOptions
          section="execution"
          modelFields={false}
          step={step}
          otherSteps={otherSteps}
          defaultReportStepIds={defaultReportStepIds}
          namedInputs={config.extraction?.extra_inputs ?? []}
          inputMode={config.extraction?.input_mode || "document"}
          surveyEnabled
          conditionStepIds={conditionStepIds}
          onChange={(patch) => onUpdate(step.id, patch)}
        />
      </div>
    );
  }

  return (
    <div ref={panel} className="flex-1 flex flex-col min-h-0">
      <div className="px-6 pt-5 pb-3">
        <div className="text-ui-meta text-ink-muted">
          {step.phase === "parallel" ? "Parallel step" : "Sequential step"}
        </div>
        <div className="flex flex-wrap items-center justify-between gap-2">
          <input
            aria-label="Step label"
            maxLength={MAX_STEP_LABEL_CHARS}
            value={step.label}
            onChange={(event) =>
              onUpdate(step.id, { label: event.target.value })
            }
            className="designer-step-title ui-input min-w-0 flex-[1_1_14rem]"
          />
          {controls}
        </div>
        <p
          className="mt-1 text-ui-label text-ink-muted"
          data-testid="step-summary"
        >
          {summary.sentence}
        </p>
      </div>

      <div
        role="tablist"
        aria-label="Step settings"
        className="ui-tabs mx-6 shrink-0 flex-wrap"
      >
        {tabs.map(([id, label]) => (
          <button
            key={id}
            type="button"
            role="tab"
            id={`step-tab-${id}`}
            aria-selected={activeTab === id}
            aria-controls={`step-panel-${id}`}
            tabIndex={activeTab === id ? 0 : -1}
            onClick={() => setActiveTab(id)}
            onKeyDown={(event) => handleTabKeyDown(event, id)}
          >
            {label}
          </button>
        ))}
      </div>

      <section
        id="step-panel-prompt"
        role="tabpanel"
        aria-labelledby="step-tab-prompt"
        hidden={activeTab !== "prompt"}
        className="flex-1 min-h-0 overflow-auto p-6"
      >
        <h3 className="mb-2 text-ui-label font-semibold">
          Reviewer instructions
        </h3>
        <div className="designer-prompt">
          <PromptEditor
            value={step.prompt}
            onChange={(prompt) => onUpdate(step.id, { prompt })}
            ariaLabel={`Prompt for ${step.label}`}
            context={
              step.phase === "sequential"
                ? {
                    kind: "sequential",
                    otherStepIds: config.steps
                      .filter((candidate) => candidate.id !== step.id)
                      .map((candidate) => candidate.id),
                  }
                : { kind: "parallel" }
            }
          />
        </div>
        <details key={step.id} className="designer-advanced">
          <summary>Advanced settings</summary>
          <div className="mt-2 flex flex-wrap gap-2">
            <Button
              size="sm"
              onClick={() => {
                onOpenAdvanced("model");
                setActiveTab("model");
              }}
            >
              Model &amp; agents
            </Button>
            <Button size="sm" onClick={() => onOpenAdvanced("schema")}>
              Output format
            </Button>
          </div>
        </details>
      </section>

      <section
        id="step-panel-inputs"
        role="tabpanel"
        aria-labelledby="step-tab-inputs"
        hidden={activeTab !== "inputs"}
        className="flex-1 min-h-0 overflow-y-auto p-5"
      >
        <div className="mb-4">
          <h3 className="text-sm font-semibold text-gray-800 dark:text-gray-200">
            Inputs &amp; dependencies
          </h3>
          <p className="mt-1 text-xs text-gray-500 dark:text-gray-400">
            Choose exactly what this step can read. Selecting an earlier report
            also makes this step wait for it.
          </p>
        </div>
        <AdvancedStepOptions
          key={`${step.id}-inputs`}
          section="inputs"
          step={step}
          otherSteps={otherSteps}
          defaultReportStepIds={defaultReportStepIds}
          namedInputs={config.extraction?.extra_inputs ?? []}
          inputMode={config.extraction?.input_mode || "document"}
          surveyEnabled={true}
          conditionStepIds={conditionStepIds}
          onChange={(patch) => onUpdate(step.id, patch)}
        />
      </section>

      <section
        id="step-panel-execution"
        role="tabpanel"
        aria-labelledby="step-tab-execution"
        hidden={activeTab !== "execution"}
        className="flex-1 min-h-0 overflow-y-auto p-5"
      >
        <div className="mb-5">
          <h3 className="text-sm font-semibold text-gray-800 dark:text-gray-200">
            When it runs
          </h3>
          <p className="mt-1 text-xs text-gray-500 dark:text-gray-400">
            Set timing, conditions, saved results, and steps to repeat for each
            file. Define result formats in Schemas.
          </p>
        </div>
        <div className="mb-5">
          <label className="block text-ui-label font-medium text-gray-600 dark:text-gray-300 mb-1.5">
            When it runs
          </label>
          <div className="flex gap-2">
            {(["parallel", "sequential"] as const).map((phase) => (
              <button
                key={phase}
                type="button"
                aria-pressed={step.phase === phase}
                onClick={() => onPhaseChange(step.id, phase)}
                className={`px-3 py-1.5 text-ui-label rounded-full border transition-colors ${
                  step.phase === phase
                    ? "border-inverse bg-inverse text-on-inverse"
                    : "border-line bg-surface text-ink-muted hover:border-line-strong"
                }`}
              >
                {phase === "parallel"
                  ? "Independently (parallel)"
                  : "After dependencies (sequential)"}
              </button>
            ))}
          </div>
        </div>
        <div className="mb-5 space-y-2">
          <div>
            <h4 className="text-xs font-medium text-gray-600 dark:text-gray-300">
              Published results
            </h4>
            <p className="mt-1 text-ui-meta text-gray-500 dark:text-gray-400">
              Tell Pipeline which step is the report people read and which
              structured findings Projects tracks.
            </p>
          </div>
          <label className="flex items-start gap-2 text-ui-label text-gray-700 dark:text-gray-300">
            <input
              type="checkbox"
              className="mt-0.5"
              disabled={!step.enabled || step.phase !== "sequential"}
              checked={config.outputs?.primary_step === step.id}
              onChange={(event) =>
                onOutputRoleChange(
                  step.id,
                  "primary_step",
                  event.target.checked,
                )
              }
            />
            <span>
              Use as the primary report
              <span className="block text-ui-meta text-gray-500 dark:text-gray-400">
                Use this step’s output as the final report.
              </span>
            </span>
          </label>
          <label className="flex items-start gap-2 text-ui-label text-gray-700 dark:text-gray-300">
            <input
              type="checkbox"
              className="mt-0.5"
              disabled={!step.enabled || step.phase !== "sequential"}
              checked={config.outputs?.findings_step === step.id}
              onChange={(event) =>
                onOutputRoleChange(
                  step.id,
                  "findings_step",
                  event.target.checked,
                )
              }
            />
            <span>
              Track findings in the project ledger
              <span className="block text-ui-meta text-gray-500 dark:text-gray-400">
                Track this step’s findings across reviews of the document.
                Pipeline adds the required findings format in Schemas.
              </span>
            </span>
          </label>
          {step.phase !== "sequential" && (
            <p className="text-ui-meta text-warning">
              Choose a sequential step for the final report or tracked findings.
            </p>
          )}
        </div>
        <AdvancedStepOptions
          key={`${step.id}-execution`}
          section="execution"
          step={step}
          otherSteps={otherSteps}
          defaultReportStepIds={defaultReportStepIds}
          namedInputs={config.extraction?.extra_inputs ?? []}
          inputMode={config.extraction?.input_mode || "document"}
          surveyEnabled={true}
          conditionStepIds={conditionStepIds}
          onChange={(patch) => onUpdate(step.id, patch)}
        />
      </section>

      <section
        id="step-panel-model"
        role="tabpanel"
        aria-labelledby="step-tab-model"
        hidden={activeTab !== "model"}
        className="flex-1 min-h-0 overflow-y-auto p-5 space-y-5"
      >
        <div>
          <h3 className="text-sm font-semibold text-gray-800 dark:text-gray-200">
            Model &amp; agents
          </h3>
          <p className="mt-1 text-xs text-gray-500 dark:text-gray-400">
            Choose providers and tools, or inherit the review-wide defaults.
          </p>
        </div>
        <div>
          <label className="block text-ui-label font-medium text-gray-500 mb-1.5">
            Tools
          </label>
          {["WebSearch"].map((tool) => {
            const active = step.tools?.includes(tool) ?? false;
            return (
              <label
                key={tool}
                className="flex items-center gap-1.5 text-ui-label text-gray-700 dark:text-gray-300 cursor-pointer"
              >
                <input
                  type="checkbox"
                  checked={active}
                  onChange={() =>
                    onUpdate(step.id, {
                      tools: active
                        ? (step.tools ?? []).filter(
                            (candidate) => candidate !== tool,
                          )
                        : [...(step.tools ?? []), tool],
                    })
                  }
                  className="rounded"
                />
                Web search
              </label>
            );
          })}
        </div>
        <AgentChips
          agents={step.agents ?? []}
          multi={step.phase === "parallel"}
          inherited={
            settings
              ? step.phase === "parallel"
                ? `Settings → Parallel review: ${providerNames(defaultParallelAgents(settings))}`
                : `Settings → Sequential steps: ${providerNames([defaultSequentialAgent(settings)])}`
              : undefined
          }
          onChange={(agents) => onUpdate(step.id, { agents })}
        />
        <ModelOverrides
          step={step}
          settings={settings}
          catalogs={catalogs}
          onChange={(patch) => onUpdate(step.id, patch)}
        />
      </section>
    </div>
  );
});
