import checkPrompt from "../../../src-tauri/prompts/auto_review/check_comments.md?raw";
import rankPrompt from "../../../src-tauri/prompts/auto_review/rank_findings.md?raw";
import {
  reviewStage,
  reviewStages,
  type ReviewStage,
} from "../../lib/reviewStages";
import { workflowSchemaClient } from "../../lib/workflowSchemaClient";

import type {
  Phase,
  StepConfig,
  MergeConfig,
  ExtractionConfig,
  ArtifactSelector,
} from "../../lib/workflowTypes";

import { confirmDialog, notify } from "../DialogService";
import { workbenchErrorMessage } from "../../lib/workbenchError";

import { type AddStepDraft } from "./AddStepDialog";

import { defaultStepContext, primaryPartsForMode } from "./utils";
import { contextForParallel } from "./parallelContext";

import { ISSUES_SCHEMA } from "./stepTemplates";
import { analyzerStep } from "../../lib/analyzers";
import { STAGE_SELECTIONS, stepSelection } from "../../lib/workflowOverview";

import type { WorkflowEditor } from "./useWorkflowEditor";
import {
  fanOutSteps,
  namedOutputs,
  prepareExtractionChange,
  referencingSteps,
  reservedStepIds,
  uniqueStepId,
  withoutStepOutputs,
  withoutStepReferences,
} from "./editorState";
const plural = (count: number, noun: string) =>
  `${count} ${noun}${count === 1 ? "" : "s"}`;

/** What a sequential step cannot keep: it runs once, with one agent. */
function lostToSequential(step: StepConfig) {
  return [
    ...((step.agents?.length ?? 0) > 1 ? ["keeps only the first agent"] : []),
    ...(step.for_each ? ["turns off “Run once for each item”"] : []),
  ];
}

export function useStepActions(
  editor: WorkflowEditor,
  onStepAdded: () => void,
) {
  const { config, editing, setConfig, setDirty, setEditing } = editor;
  const { activeProfileRef, promptResetRequestRef } = editor.identity;
  const updateStep = (id: string, patch: Partial<StepConfig>) => {
    setConfig((current) => {
      if (!current) return current;
      const outputs = { ...(current.outputs ?? {}) };
      if (patch.output_schema === null && outputs.findings_step === id) {
        outputs.findings_step = "";
      }
      return {
        ...current,
        outputs,
        steps: current.steps.map((step) =>
          step.id === id ? { ...step, ...patch } : step,
        ),
      };
    });
    setDirty(true);
  };

  const updateStepPhase = async (id: string, phase: Phase) => {
    if (!config) return;
    const inputMode = config.extraction?.input_mode || "document";
    const target = config.steps.find((step) => step.id === id);
    const parallel =
      phase === "parallel" && target
        ? contextForParallel(target.context, inputMode)
        : null;
    if (
      parallel &&
      parallel.removed > 0 &&
      !(await confirmDialog(
        `This step reads results from ${parallel.removed} other step${parallel.removed === 1 ? "" : "s"}. Parallel steps run independently, so switching removes that access${parallel.addsPrimary ? " and lets the step read the primary input instead" : ""}. Continue?`,
        {
          title: "Change when this step runs?",
          confirmLabel: "Change and remove access",
          destructive: true,
        },
      ))
    ) {
      return;
    }
    const lost =
      phase === "sequential" && target ? lostToSequential(target) : [];
    if (
      lost.length > 0 &&
      !(await confirmDialog(
        `A sequential step runs once with one agent, so switching ${lost.join(" and ")}. Continue?`,
        {
          title: "Change when this step runs?",
          confirmLabel: "Change step",
          destructive: true,
        },
      ))
    ) {
      return;
    }
    setConfig((current) => {
      if (!current) return current;
      const outputs = { ...(current.outputs ?? {}) };
      if (phase !== "sequential") {
        if (outputs.primary_step === id) outputs.primary_step = "";
        if (outputs.findings_step === id) outputs.findings_step = "";
      }
      return {
        ...current,
        outputs,
        steps: current.steps.map((step) =>
          step.id !== id
            ? step
            : phase === "parallel"
              ? {
                  ...step,
                  phase,
                  context: contextForParallel(step.context, inputMode).context,
                }
              : {
                  ...step,
                  phase,
                  ...((step.agents?.length ?? 0) > 1 && {
                    agents: step.agents.slice(0, 1),
                  }),
                  ...(step.for_each && { for_each: null }),
                },
        ),
      };
    });
    setDirty(true);
  };

  const updateOutputRole = (
    id: string,
    role: "primary_step" | "findings_step",
    enabled: boolean,
  ) => {
    setConfig((current) => {
      if (!current) return current;
      const outputs = { ...(current.outputs ?? {}) };
      outputs[role] = enabled ? id : outputs[role] === id ? "" : outputs[role];
      return {
        ...current,
        outputs,
        steps:
          role === "findings_step"
            ? current.steps.map((step) => {
                if (step.id !== id) return step;
                // A check publishes Pipeline's own fixed findings and may not
                // carry a schema, so this also clears one left in a draft.
                if (step.kind === "analyzer") {
                  return step.output_schema
                    ? { ...step, output_schema: null }
                    : step;
                }
                return enabled && !step.output_schema
                  ? { ...step, output_schema: ISSUES_SCHEMA }
                  : step;
              })
            : current.steps,
      };
    });
    setDirty(true);
  };

  const updateMerge = (patch: Partial<MergeConfig>) => {
    setConfig((current) =>
      current
        ? {
            ...current,
            merge: { ...current.merge, ...patch },
          }
        : current,
    );
    setDirty(true);
  };

  const updateExtraction = async (patch: Partial<ExtractionConfig>) => {
    if (!config) return;
    const { config: nextConfig, removedSelectors } = prepareExtractionChange(
      config,
      patch,
    );
    if (
      removedSelectors > 0 &&
      !(await confirmDialog(
        `This change removes ${removedSelectors} artifact access rule${removedSelectors === 1 ? "" : "s"} from review steps. Continue?`,
        {
          title: "Remove access rules?",
          confirmLabel: "Change and remove rules",
          destructive: true,
        },
      ))
    ) {
      return;
    }
    setConfig(nextConfig);
    setDirty(true);
  };

  const updateStepEnabled = async (id: string, enabled: boolean) => {
    if (!config) return;
    const repeating = fanOutSteps(
      config.steps.filter((step) => step.enabled),
      id,
    );
    if (!enabled && repeating.length > 0) {
      notify(
        `“${repeating[0].label}” runs once for each item in this step’s results. Change “Run once for each item” on that step before disabling this one.`,
      );
      return;
    }
    const affected = enabled ? [] : referencingSteps(config, id);
    const named = enabled ? [] : namedOutputs(config, id);
    if (
      affected.length + named.length > 0 &&
      !(await confirmDialog(
        `Disabling this step removes ${[
          ...(affected.length
            ? [
                `dependencies or artifact access from ${plural(affected.length, "downstream step")}`,
              ]
            : []),
          ...(named.length ? [plural(named.length, "named output")] : []),
        ].join(" and ")}. Continue?`,
        {
          title: "Disable this step?",
          confirmLabel: "Disable step",
          destructive: true,
        },
      ))
    ) {
      return;
    }
    const nextConfig = {
      ...config,
      outputs: enabled
        ? config.outputs
        : withoutStepOutputs(config.outputs, id),
      steps: config.steps.map((step) => {
        if (step.id === id) return { ...step, enabled };
        if (enabled) return step;
        return withoutStepReferences(step, id);
      }),
    };
    setConfig(nextConfig);
    setDirty(true);
  };

  const resetParallelTemplate = async (source: "generic" | "paper") => {
    const request = ++promptResetRequestRef.current;
    const profile = activeProfileRef.current;
    try {
      const template =
        source === "generic"
          ? await workflowSchemaClient.defaultPrompt({
              name: "parallel_context_generic",
            })
          : await workflowSchemaClient.parallelTemplate();
      if (
        request !== promptResetRequestRef.current ||
        activeProfileRef.current !== profile
      )
        return;
      setConfig((current) =>
        current ? { ...current, parallel_context_template: template } : current,
      );
      setDirty(true);
    } catch (error) {
      if (
        request === promptResetRequestRef.current &&
        activeProfileRef.current === profile
      ) {
        notify(
          `Couldn't reset the parallel context template. ${workbenchErrorMessage(error)}`,
        );
      }
    }
  };

  const addStep = async (draft: AddStepDraft) => {
    if (!config) return;
    if (draft.mode === "check") {
      if (!draft.analyzer) throw new Error("Select a Pipeline check.");
      let checkId = draft.analyzer.info.id;
      let checkSuffix = 2;
      while (
        STAGE_SELECTIONS.has(checkId) ||
        config.steps.some((step) => step.id === checkId)
      ) {
        checkId = `${draft.analyzer.info.id}_${checkSuffix++}`;
      }
      const check = analyzerStep(
        draft.analyzer.info,
        checkId,
        draft.analyzer.network,
      );
      const firstSequential = config.steps.findIndex(
        (candidate) => candidate.phase === "sequential",
      );
      const steps = config.steps.slice();
      steps.splice(
        firstSequential < 0 ? steps.length : firstSequential,
        0,
        check,
      );
      setConfig({ ...config, steps });
      onStepAdded();
      setEditing(stepSelection(checkId));
      setDirty(true);
      return;
    }
    const inputMode = config.extraction?.input_mode || "document";
    let template: StepConfig | null = null;
    if (draft.mode === "adaptive") {
      if (!draft.templateId)
        throw new Error("Select an adaptive agent to copy.");
      template = await workflowSchemaClient.specialistStep({
        id: draft.templateId,
      });
    }

    const baseId = template
      ? `manual_${template.id}`
      : draft.label
          .toLowerCase()
          .replace(/[^a-z0-9]+/g, "_")
          .replace(/^_+|_+$/g, "") || "custom_step";
    const id = uniqueStepId(
      baseId,
      config.steps,
      await reservedStepIds(config),
    );

    const priorReports: ArtifactSelector[] = config.steps
      .filter((step) => step.enabled)
      .map((step) => ({ kind: "step", step: step.id, parts: ["report"] }));
    const primaryParts = primaryPartsForMode(inputMode);
    const stage =
      draft.mode === "guided" && draft.output in reviewStages
        ? (draft.output as ReviewStage)
        : undefined;
    const context = (() => {
      if (stage === "checked-findings" || stage === "ranked-findings") {
        const check = stage === "checked-findings";
        const sources = config.steps.filter(
          (s) =>
            s.enabled &&
            reviewStage(s) === (check ? "review-comments" : "checked-findings"),
        );
        if (!sources.length)
          throw new Error(
            check
              ? "Add a step that produces Review comments first."
              : "Add a step that produces Checked findings first.",
          );
        const include: ArtifactSelector[] = (
          check ? sources : sources.slice(-1)
        ).map((s) => ({ kind: "step", step: s.id, parts: ["report"] }));
        if (check && primaryParts.length)
          include.unshift({ kind: "primary", parts: primaryParts });
        return { include };
      }
      if (
        draft.mode === "adaptive" ||
        draft.mode === "blank" ||
        draft.contextPreset === "standard"
      ) {
        return defaultStepContext(draft.phase, inputMode, true, config.steps);
      }
      if (draft.contextPreset === "input") {
        return {
          include: primaryParts.length
            ? [{ kind: "primary" as const, parts: primaryParts }]
            : [],
        };
      }
      if (draft.contextPreset === "prior_reports") {
        return { include: priorReports };
      }
      return { include: [] };
    })();

    const prompt = (() => {
      if (template) return template.prompt;
      if (stage === "checked-findings" || stage === "ranked-findings")
        return [
          draft.instructions,
          stage === "checked-findings" ? checkPrompt : rankPrompt,
        ].join("\n\n");
      if (draft.mode === "blank") {
        return draft.phase === "parallel"
          ? `# ${draft.label}\n\nDescribe what this step should evaluate.\n\n## Method\n\n...\n\n## Output structure\n\n...`
          : `You are performing a custom analysis step.\n\nDOCUMENT OVERVIEW:\n{orientation}\n\nPRIOR OUTPUTS:\n{prior_outputs}\n\nLAST OUTPUT:\n{last_output}\n\n[Your instructions here]`;
      }
      const contextBlocks: string[] = [];
      if (context.include.some((selector) => selector.kind === "survey")) {
        contextBlocks.push("DOCUMENT OVERVIEW:\n{orientation}");
      }
      if (
        context.include.some(
          (selector) =>
            selector.kind === "step" && selector.parts.includes("report"),
        )
      ) {
        contextBlocks.push("PRIOR OUTPUTS:\n{prior_outputs}");
      }
      const outputInstruction =
        stage === "review-comments"
          ? "Return only specific, supported comments using the supplied schema. Include evidence and the smallest credible remedy. Return an empty findings list if appropriate."
          : draft.output === "issues"
            ? "Populate the configured issues schema with the completed findings."
            : "Return a clear, self-contained markdown report.";
      return [
        `# ${draft.label}`,
        ...contextBlocks,
        `## Task\n\n${draft.instructions}`,
        `## Output\n\n${outputInstruction}`,
      ].join("\n\n");
    })();

    const step: StepConfig = template
      ? {
          ...template,
          id,
          enabled: true,
          after: [...(template.after ?? [])],
          context,
        }
      : {
          id,
          label: draft.label,
          enabled: true,
          phase: draft.phase,
          tools: [],
          agents: [],
          prompt,
          after: [],
          context,
          output_schema: stage
            ? {
                type: "object",
                "x-pipeline-schema": stage,
                ...(stage === "checked-findings"
                  ? { "x-pipeline-group-size": 14 }
                  : {}),
              }
            : draft.mode === "guided" && draft.output === "issues"
              ? ISSUES_SCHEMA
              : null,
        };
    const insertionIndex =
      step.phase === "parallel"
        ? config.steps.findIndex(
            (candidate) => candidate.phase === "sequential",
          )
        : -1;
    const steps = config.steps.slice();
    steps.splice(insertionIndex < 0 ? steps.length : insertionIndex, 0, step);
    const publishesFindings =
      draft.mode === "guided" &&
      (draft.output === "issues" || stage === "ranked-findings") &&
      step.phase === "sequential";
    setConfig({
      ...config,
      steps,
      outputs: publishesFindings
        ? { ...(config.outputs ?? {}), primary_step: id, findings_step: id }
        : config.outputs,
    });
    onStepAdded();
    setEditing(stepSelection(id));
    setDirty(true);
  };

  const removeStep = async (id: string) => {
    if (!config) return;
    const step = config.steps.find((candidate) => candidate.id === id);
    const repeating = fanOutSteps(config.steps, id);
    if (repeating.length > 0) {
      notify(
        `“${repeating[0].label}” runs once for each item in this step’s results. Change “Run once for each item” on that step before removing this one.`,
      );
      return;
    }
    const affected = referencingSteps(config, id);
    const named = namedOutputs(config, id);
    const removed = [
      ...(affected.length
        ? [`references from ${plural(affected.length, "downstream step")}`]
        : []),
      ...(named.length ? [plural(named.length, "named output")] : []),
    ];
    const consequence = removed.length
      ? ` It will also remove ${removed.join(" and ")}.`
      : "";
    if (
      !(await confirmDialog(`Remove “${step?.label ?? id}”?${consequence}`, {
        title: "Remove this step?",
        confirmLabel: "Remove step",
        destructive: true,
      }))
    )
      return;
    const nextConfig = {
      ...config,
      outputs: withoutStepOutputs(config.outputs, id),
      steps: config.steps
        .filter((step) => step.id !== id)
        .map((step) => withoutStepReferences(step, id)),
    };
    setConfig(nextConfig);
    if (editing === stepSelection(id)) setEditing(null);
    setDirty(true);
  };

  const moveSequentialStep = (id: string, direction: -1 | 1) => {
    if (!config) return;
    const step = config.steps.find((candidate) => candidate.id === id);
    if (!step || step.phase !== "sequential") return;
    const peers = config.steps.filter(
      (candidate) => candidate.phase === "sequential",
    );
    const position = peers.findIndex((candidate) => candidate.id === id);
    const target = peers[position + direction];
    if (!target) return;
    const fromIndex = config.steps.findIndex(
      (candidate) => candidate.id === id,
    );
    const toIndex = config.steps.findIndex(
      (candidate) => candidate.id === target.id,
    );
    const steps = config.steps.slice();
    [steps[fromIndex], steps[toIndex]] = [steps[toIndex], steps[fromIndex]];
    setConfig({ ...config, steps });
    setDirty(true);
  };

  return {
    updateStep,
    updateStepPhase,
    updateOutputRole,
    updateMerge,
    updateExtraction,
    updateStepEnabled,
    resetParallelTemplate,
    addStep,
    removeStep,
    moveSequentialStep,
  };
}
export type StepActions = ReturnType<typeof useStepActions>;
