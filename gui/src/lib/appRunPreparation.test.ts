import { describe, expect, it } from "vitest";
import { configForRunPreview } from "./appRunPreparation";
import type { RosterEntry } from "./reviewModelTypes";
import type { PipelineConfig, StepConfig } from "./workflowTypes";

const step = (id: string, patch: Partial<StepConfig>): StepConfig => ({
  id,
  label: id,
  prompt: "",
  enabled: true,
  phase: "sequential",
  tools: [],
  agents: [],
  context: { include: [] },
  ...patch,
});

describe("configForRunPreview", () => {
  it("keeps workflow model and thinking pins when only PDF reading changes", () => {
    const config = {
      merge: { agents: [] },
      steps: [
        step("review", {
          phase: "parallel",
          model: "pinned-model",
          effort: "high",
        }),
      ],
    } as unknown as PipelineConfig;
    const preview = configForRunPreview(config, ["codex"], {
      agents: [],
      model_overrides: {},
      effort_overrides: {},
      extraction_method: "pdftotext",
    });
    expect(preview.steps[0]).toMatchObject({
      agents: ["codex"],
      model: "pinned-model",
      effort: "high",
    });
    expect(config.steps[0].agents).toEqual([]);
  });
  it("fills inherited steps with the providers they will run on", () => {
    const config = {
      merge: { enabled: true, prompt: "", agents: [] },
      steps: [
        step("review", { phase: "parallel" }),
        step("write", {}),
        step("pinned", { agents: ["local"] }),
      ],
    } as unknown as PipelineConfig;

    const preview = configForRunPreview(
      config,
      ["claude", "codex"],
      null,
      "claude",
      "antigravity",
    );

    expect(preview.steps.map((item) => item.agents)).toEqual([
      ["claude", "codex"],
      ["antigravity"],
      ["local"],
    ]);
    expect(preview.merge.agents).toEqual(["claude"]);
  });
  it("shows each step on the added models the plan gives it", () => {
    const config = {
      merge: { enabled: true, prompt: "", agents: [] },
      steps: [step("review", { phase: "parallel" }), step("rank", {})],
    } as unknown as PipelineConfig;
    const call = (stage: string, step_ids: string[], provider: string) => ({
      stage,
      label: "",
      step_ids,
      step_labels: step_ids,
      provider,
      transport: "cli",
      model: { mode: "pinned", model: `${provider}-model` },
      effort: provider === "claude" ? "max" : "",
      source: "review",
      note: null,
    });
    const preview = configForRunPreview(
      config,
      ["codex"],
      {
        review: { provider: "codex", model: "", effort: "" },
        agents: [],
        model_overrides: {},
        effort_overrides: {},
        added_models: [{ provider: "claude", model: "", effort: "max" }],
        stage_models: { review: [0, 1], check: [1] },
      },
      "codex",
      "codex",
      [
        call("parallel", ["review"], "codex"),
        call("parallel", ["review"], "claude"),
        call("merge", [], "claude"),
        call("sequential", ["rank"], "claude"),
      ] as RosterEntry[],
    );
    expect(preview.steps.map((item) => item.agents)).toEqual([
      ["codex", "claude"],
      ["claude"],
    ]);
    expect(preview.steps[1].effort_overrides).toEqual({ claude: "max" });
    expect(preview.merge.agents).toEqual(["claude"]);
  });
});
