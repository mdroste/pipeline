import { act, renderHook } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { AUTO_REVIEW_CONTRACT } from "../../lib/autoReview";
import type { AutoReviewCatalog } from "../../lib/reviewCatalogTypes";
import type { PipelineConfig } from "../../lib/workflowTypes";
import { reservedStepIds, uniqueStepId } from "./editorState";
import { useStepActions } from "./useStepActions";
import type { WorkflowEditor } from "./useWorkflowEditor";

const mocks = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke }));
vi.mock("../DialogService", () => ({
  confirmDialog: vi.fn().mockResolvedValue(true),
  notify: vi.fn(),
}));

const role = (id: string) => ({
  id,
  label: id,
  level: "method" as const,
  description: "",
  exclusions: "",
});
const catalog: AutoReviewCatalog = {
  contract: AUTO_REVIEW_CONTRACT,
  revision: "sha256:test",
  subjectCount: 1,
  methodCount: 2,
  genreCount: 1,
  disciplines: [
    {
      id: "economics",
      label: "Economics",
      roles: [role("subject_economics_macro")],
    },
  ],
  methodFamilies: [
    {
      id: "formal_conceptual",
      label: "Formal",
      roles: [role("formal_proofs"), role("methods")],
    },
  ],
};

function workflow(autoReview: boolean): PipelineConfig {
  return {
    steps: [
      {
        id: "technical",
        label: "Technical",
        prompt: "",
        enabled: true,
        phase: "parallel",
        tools: [],
        agents: [],
        after: [],
        context: { include: [] },
      },
    ],
    merge: { enabled: false, prompt: "", agents: [] },
    extraction: { method: "" },
    use_orientation: true,
    orientation_prompt: "",
    parallel_context_template: "",
    ...(autoReview && {
      orientation_schema: { "x-pipeline-contract": AUTO_REVIEW_CONTRACT },
    }),
  } as PipelineConfig;
}

function addBlankStep(config: PipelineConfig, label: string) {
  const setConfig = vi.fn();
  const editor = {
    config,
    editing: null,
    setConfig,
    setDirty: vi.fn(),
    setEditing: vi.fn(),
    identity: {
      activeProfileRef: { current: "" },
      promptResetRequestRef: { current: 0 },
    },
  } as unknown as WorkflowEditor;
  const { result } = renderHook(() => useStepActions(editor, vi.fn()));
  const added = act(() =>
    result.current.addStep({
      mode: "blank",
      label,
      instructions: "",
      phase: "parallel",
      contextPreset: "standard",
      output: "report",
    }),
  );
  const ids = () =>
    (setConfig.mock.calls[0][0] as PipelineConfig).steps.map((step) => step.id);
  return { added, ids, setConfig };
}

beforeEach(() => {
  mocks.invoke.mockReset();
  mocks.invoke.mockImplementation(async (cmd: string) => {
    if (cmd === "get_auto_review_catalog") return catalog;
    throw new Error(`unexpected command: ${cmd}`);
  });
});

describe("step ids Auto Review keeps for its specialists", () => {
  it.each([
    ["Methods", "methods_2"],
    ["Formal Proofs", "formal_proofs_2"],
    ["Subject Economics Macro", "subject_economics_macro_2"],
  ])(
    "numbers a new “%s” step in an Auto Review workflow",
    async (label, id) => {
      const { added, ids } = addBlankStep(workflow(true), label);
      await added;
      expect(ids()).toEqual(["technical", id]);
    },
  );

  it("leaves the label's id alone in other workflows", async () => {
    const { added, ids } = addBlankStep(workflow(false), "Formal Proofs");
    await added;
    expect(ids()).toEqual(["technical", "formal_proofs"]);
    expect(mocks.invoke).not.toHaveBeenCalled();
  });

  it("adds no step when the specialist list does not load", async () => {
    mocks.invoke.mockRejectedValue(new Error("backend unavailable"));
    const { added, setConfig } = addBlankStep(workflow(true), "Methods");
    await expect(added).rejects.toThrow(
      /specialist list did not load.*backend unavailable/,
    );
    expect(setConfig).not.toHaveBeenCalled();
  });

  it("lists every subject and method id, and keeps the stage ids taken", async () => {
    const reserved = await reservedStepIds(workflow(true));
    expect(reserved).toEqual([
      "subject_economics_macro",
      "formal_proofs",
      "methods",
    ]);
    expect(uniqueStepId("formal_proofs", [], reserved)).toBe("formal_proofs_2");
    expect(uniqueStepId("merge", [], reserved)).toBe("merge_2");
  });
});
