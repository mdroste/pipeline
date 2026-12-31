import { memo, useEffect, useRef, useState } from "react";
import Tooltip from "../../ui/Tooltip";
import type { WorkflowLintWarning } from "../../lib/workflowLint";
import type { ReactNode } from "react";
import type {
  MergeConfig,
  PipelineConfig,
  Phase,
  StepConfig,
  VarSpec,
} from "../../lib/workflowTypes";
import type { ModelCatalog } from "../../lib/reviewModelTypes";
import type { Settings } from "../../lib/settingsTypes";
import {
  defaultMergeAgent,
  defaultParallelAgents,
  defaultSequentialAgent,
  PROVIDER_LABELS,
  type Provider,
} from "../../lib/providers";
import useTabList from "../../hooks/useTabList";
import Button from "../../ui/Button";
import Checkbox from "../../ui/Checkbox";
import SectionHeading from "../../ui/SectionHeading";
import SegmentedControl from "../../ui/SegmentedControl";
import Switch from "../../ui/Switch";
import Tabs from "../../ui/Tabs";
import PromptEditor from "../PromptEditor";
import AdvancedStepOptions from "./AdvancedStepOptions";
import ArtifactContextEditor from "./ArtifactContextEditor";
import AnalyzerStepPanel from "./AnalyzerStepPanel";
import AgentChips from "./AgentChips";
import { MAX_STEP_LABEL_CHARS } from "./editorState";
import ModelOverrides from "./ModelOverrides";
import { describeStep } from "./stepSummary";
import {
  MemoizedCalibrateSection as CalibrateSection,
  MemoizedVariablesEditor as VariablesEditor,
} from "./ProfileSettingsEditors";
import useShownWhenSet from "./useShownWhenSet";

const providerNames = (agents: string[]) =>
  agents
    .map((agent) => PROVIDER_LABELS[agent as Provider] ?? agent)
    .join(" + ");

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
      <div className="p-4 border-b border-line space-y-3">
        <Switch
          label="Combine models’ answers"
          checked={merge.enabled}
          onChange={(enabled) => onChange({ enabled })}
        />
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
          ariaLabel="Prompt for combining models’ answers"
        />
      </div>
    </div>
  );
});

export function PipelineSettingsEditorPanel({
  config,
  activeProfile,
  advanced,
  onContextCacheChange,
  onVariablesChange,
  onCalibrationAppend,
  onResetParallelTemplate,
  onParallelTemplateChange,
}: {
  config: PipelineConfig;
  activeProfile: string;
  advanced: boolean;
  onContextCacheChange: (enabled: boolean) => void;
  onVariablesChange: (variables: VarSpec[]) => void;
  onCalibrationAppend: (stepId: string, text: string) => void;
  onResetParallelTemplate: (source: "generic" | "paper") => void;
  onParallelTemplateChange: (template: string) => void;
}) {
  return (
    <div className="flex-1 flex flex-col min-h-0 overflow-y-auto">
      <div className="p-4 space-y-5">
        <SectionHeading level={3}>Workflow settings</SectionHeading>

        <div>
          <Switch
            label="Reuse shared input context"
            checked={config.context_cache?.enabled ?? false}
            onChange={onContextCacheChange}
          />
          <p className="mt-0.5 text-ui-meta text-ink-muted">
            Prepares the document once for all steps, so providers that support
            it process less.
          </p>
        </div>

        <VariablesEditor
          variables={config.variables ?? []}
          advanced={advanced}
          onChange={onVariablesChange}
        />
        <CalibrateSection
          onAppend={onCalibrationAppend}
          profileId={activeProfile}
        />

        <div className="space-y-1.5">
          <SectionHeading
            level={4}
            action={
              <div className="flex flex-wrap items-center gap-1">
                <Tooltip label="Include the document overview, step instructions, and file path.">
                  <Button
                    size="sm"
                    variant="quiet"
                    onClick={() => onResetParallelTemplate("generic")}
                  >
                    Reset to generic
                  </Button>
                </Tooltip>
                <Tooltip label="Give reviewers the paper type, guidance on figures, and instructions for identifying problems.">
                  <Button
                    size="sm"
                    variant="quiet"
                    onClick={() => onResetParallelTemplate("paper")}
                  >
                    Reset to paper review
                  </Button>
                </Tooltip>
              </div>
            }
          >
            Wrapper for parallel prompts
          </SectionHeading>
          <PromptEditor
            value={config.parallel_context_template}
            onChange={onParallelTemplateChange}
            context={{ kind: "parallel_template" }}
            ariaLabel="Wrapper for parallel prompts"
            rows={16}
            fillHeight={false}
          />
        </div>
      </div>
    </div>
  );
}

type StepTab = "prompt" | "inputs" | "execution" | "model";
const STEP_TABS: Array<{ value: StepTab; label: string }> = [
  { value: "prompt", label: "Prompt" },
  { value: "inputs", label: "Inputs" },
  { value: "execution", label: "When it runs" },
  { value: "model", label: "Model and agents" },
];

/** Whether a step sets anything on its Model and agents tab. */
const usesModelSettings = (step: StepConfig) =>
  !!(
    step.agents?.length ||
    step.tools?.length ||
    step.model ||
    step.effort ||
    Object.keys(step.model_overrides ?? {}).length ||
    Object.keys(step.effort_overrides ?? {}).length
  );

/** One step. Basic leaves out the settings that belong to Advanced, except
 *  those this step already uses. */
export const StepEditorPanel = memo(function StepEditorPanel({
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
  const [activeTab, setActiveTab] = useState<StepTab>("prompt");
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
  const showsModel = useShownWhenSet(
    advanced,
    usesModelSettings(step),
    step.id,
  );
  const tabs = STEP_TABS.filter((tab) => showsModel || tab.value !== "model");
  const tabList = useTabList(
    tabs.map((tab) => tab.value),
    activeTab,
    setActiveTab,
  );
  useEffect(() => {
    if (!showsModel && activeTab === "model") setActiveTab("prompt");
  }, [activeTab, showsModel]);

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
        <div className="px-5 pb-5">
          <AdvancedStepOptions
            key={step.id}
            modelFields={false}
            advanced={advanced}
            step={step}
            otherSteps={otherSteps}
            conditionStepIds={conditionStepIds}
            onChange={(patch) => onUpdate(step.id, patch)}
          />
        </div>
      </div>
    );
  }

  return (
    <div ref={panel} className="flex-1 flex flex-col min-h-0">
      <div className="px-6 pt-5 pb-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <input
            aria-label="Step label"
            maxLength={MAX_STEP_LABEL_CHARS}
            value={step.label}
            onChange={(event) =>
              onUpdate(step.id, { label: event.target.value })
            }
            className="designer-step-title min-w-0 flex-[1_1_14rem]"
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

      <Tabs
        label="Step settings"
        value={activeTab}
        tabs={tabs}
        list={tabList}
        className="mx-6 shrink-0"
      />

      <section
        {...tabList.panelProps("prompt")}
        hidden={activeTab !== "prompt"}
        className="flex-1 min-h-0 overflow-auto p-6"
      >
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
      </section>

      <section
        {...tabList.panelProps("inputs")}
        hidden={activeTab !== "inputs"}
        className="flex-1 min-h-0 overflow-y-auto p-5"
      >
        <ArtifactContextEditor
          key={step.id}
          step={step}
          otherSteps={otherSteps}
          defaultReportStepIds={defaultReportStepIds}
          namedInputs={config.extraction?.extra_inputs ?? []}
          inputMode={config.extraction?.input_mode || "document"}
          surveyEnabled
          advanced={advanced}
          onChange={(context) => onUpdate(step.id, { context })}
        />
      </section>

      <section
        {...tabList.panelProps("execution")}
        hidden={activeTab !== "execution"}
        className="flex-1 min-h-0 overflow-y-auto p-5 space-y-5"
      >
        <div className="space-y-1.5">
          <p className="ui-field-label">Runs</p>
          <SegmentedControl<Phase>
            label="Runs"
            value={step.phase}
            options={[
              { value: "parallel", label: "Independently (parallel)" },
              {
                value: "sequential",
                label: "After dependencies (sequential)",
              },
            ]}
            onChange={(phase) => onPhaseChange(step.id, phase)}
          />
        </div>
        <fieldset className="space-y-2">
          <legend className="ui-field-label mb-1.5">Published results</legend>
          <Checkbox
            label="Use as the primary report"
            disabled={!step.enabled || step.phase !== "sequential"}
            checked={config.outputs?.primary_step === step.id}
            onChange={(checked) =>
              onOutputRoleChange(step.id, "primary_step", checked)
            }
          />
          <Checkbox
            label="Use these findings for project revisions"
            description="Gives this step the findings format."
            disabled={!step.enabled || step.phase !== "sequential"}
            checked={config.outputs?.findings_step === step.id}
            onChange={(checked) =>
              onOutputRoleChange(step.id, "findings_step", checked)
            }
          />
          {step.phase !== "sequential" && (
            <p className="text-ui-meta text-warning">
              Choose a sequential step for the final report or tracked findings.
            </p>
          )}
        </fieldset>
        <AdvancedStepOptions
          key={step.id}
          advanced={advanced}
          step={step}
          otherSteps={otherSteps}
          conditionStepIds={conditionStepIds}
          onChange={(patch) => onUpdate(step.id, patch)}
        />
      </section>

      {showsModel && (
        <section
          {...tabList.panelProps("model")}
          hidden={activeTab !== "model"}
          className="flex-1 min-h-0 overflow-y-auto p-5 space-y-5"
        >
          <Checkbox
            label="Web search"
            checked={step.tools?.includes("WebSearch") ?? false}
            onChange={(checked) =>
              onUpdate(step.id, {
                tools: checked
                  ? [...(step.tools ?? []), "WebSearch"]
                  : (step.tools ?? []).filter((tool) => tool !== "WebSearch"),
              })
            }
          />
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
            key={step.id}
            step={step}
            settings={settings}
            catalogs={catalogs}
            onChange={(patch) => onUpdate(step.id, patch)}
          />
        </section>
      )}
    </div>
  );
});
