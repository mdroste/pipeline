import { describe, expect, it } from "vitest";
import {
  addModel,
  adoptWorkflowModels,
  changeModel,
  COMBINE,
  fitWorkflow,
  gridModels,
  gridStages,
  modelsFor,
  removeModel,
  sameModels,
  settingsModels,
  shownStages,
  SPECIALISTS,
  toggleStage,
  toggleStep,
} from "./modelGrid";
import type {
  ReviewModelChoice,
  RosterEntry,
  RunModelOverrides,
} from "./reviewModelTypes";
import { fitThinking, thinkingLevels } from "./reviewThinking";
import type { Settings } from "./settingsTypes";
import type { PipelineConfig, StepConfig } from "./workflowTypes";

const step = (id: string, patch: Partial<StepConfig> = {}): StepConfig => ({
  id,
  label: id,
  prompt: "",
  enabled: true,
  phase: "parallel",
  tools: [],
  agents: [],
  context: { include: [] },
  ...patch,
});

const model = (
  provider: string,
  name = "",
  effort = "",
): ReviewModelChoice => ({
  provider,
  model: name,
  effort,
});

const config = (patch: Partial<PipelineConfig> = {}) =>
  ({
    merge: { enabled: true, prompt: "", agents: [] },
    orientation_schema: { "x-pipeline-contract": "auto-review-v2" },
    steps: [
      step("claims"),
      step("literature"),
      step("refs", { kind: "analyzer" }),
      step("off", { enabled: false }),
      step("check", { phase: "sequential" }),
      step("rank", { phase: "sequential" }),
    ],
    ...patch,
  }) as PipelineConfig;

const astra = model("codex", "astra", "xhigh");
const opus = model("claude", "opus", "max");
const mini = model("codex", "mini", "low");
const start: RunModelOverrides = {
  review: astra,
  agents: [],
  model_overrides: {},
  effort_overrides: {},
};
const paper = config();
const add = (value: RunModelOverrides, choice: ReviewModelChoice) =>
  addModel(value, gridStages(paper, value), choice);
const stage = (
  value: RunModelOverrides,
  id: "plan" | "review" | "check",
  column: number,
) => toggleStage(value, gridStages(paper, value), id, column);
const one = (value: RunModelOverrides, id: string, column: number) =>
  toggleStep(value, gridStages(paper, value), id, column);
/** Every shown step and the columns that run it. */
const runs = (value: RunModelOverrides) =>
  Object.fromEntries(
    shownStages(gridStages(paper, value)).flatMap((item) =>
      item.steps.map((each) => [each.id, modelsFor(value, item, each)]),
    ),
  );

describe("the grid's rows", () => {
  it("groups a paper review's model calls into three stages", () => {
    const shown = shownStages(gridStages(paper, start));
    expect(
      shown.map(({ label, steps }) => [label, steps.map(({ id }) => id)]),
    ).toEqual([
      ["Plan", ["@plan"]],
      ["Review", ["claims", "literature", SPECIALISTS]],
      ["Check and rank", ["check", "rank"]],
    ]);
  });

  it("lists combining only once two models review the same step", () => {
    const both = add(start, opus);
    expect(Object.keys(runs(both))).toContain(COMBINE);
    const split = one(one(both, "claims", 1), "literature", 1);
    expect(Object.keys(runs(split))).toContain(COMBINE);
    expect(Object.keys(runs(one(split, SPECIALISTS, 1)))).not.toContain(
      COMBINE,
    );
  });

  it("names a lone follow-up step and leaves out stages a workflow lacks", () => {
    const labels = (steps: StepConfig[]) =>
      shownStages(
        gridStages(config({ steps, orientation_schema: null }), start),
      ).map(({ label }) => label);
    expect(
      labels([step("read"), step("write", { phase: "sequential" })]),
    ).toEqual(["Plan", "Review", "write"]);
    expect(
      labels([
        step("a", { phase: "sequential" }),
        step("b", { phase: "sequential" }),
      ]),
    ).toEqual(["Plan", "Steps"]);
  });
});

describe("choosing models", () => {
  it("adds a model to the reviewers and leaves the rest", () => {
    const value = add(start, opus);
    expect(value.stage_models).toEqual({ review: [0, 1] });
    expect(value.step_models).toBeUndefined();
  });

  it("adds a second model from one provider without assigning it", () => {
    const value = add(start, mini);
    expect(gridModels(value)).toEqual([astra, mini]);
    expect(value.stage_models).toBeUndefined();
    // Ticking it on a reviewer swaps the two; a step never runs both.
    expect(runs(one(value, "claims", 1)).claims).toEqual([1]);
    expect(stage(value, "review", 1).stage_models).toEqual({ review: [1] });
  });

  it("gives a stage that takes one model to the last one ticked", () => {
    const value = stage(add(start, opus), "check", 1);
    expect(value.stage_models).toEqual({ review: [0, 1], check: [1] });
    expect(runs(value)[COMBINE]).toEqual([1]);
    expect(stage(value, "check", 1)).toEqual(value);
  });

  it("saves only the steps that differ from their stage", () => {
    const value = one(add(start, opus), "rank", 1);
    expect(value.step_models).toEqual({ rank: [1] });
    expect(value.stage_models).toEqual({ review: [0, 1] });
    const whole = one(one(value, "check", 1), COMBINE, 1);
    expect(whole.stage_models).toEqual({ review: [0, 1], check: [1] });
    expect(whole.step_models).toBeUndefined();
  });

  it("keeps the last model on a step and on a stage", () => {
    expect(runs(one(start, "claims", 0)).claims).toEqual([0]);
    expect(stage(start, "review", 0)).toEqual(start);
    const both = add(start, opus);
    expect(stage(both, "review", 0).stage_models).toEqual({ review: [1] });
  });

  it("returns a removed model's steps to the review model and renumbers", () => {
    const three = stage(
      add(add(start, opus), model("antigravity")),
      "check",
      2,
    );
    const value = removeModel(three, gridStages(paper, three), 1);
    expect(value.added_models).toEqual([model("antigravity")]);
    expect(value.stage_models).toEqual({ review: [0, 1], check: [1] });
    const none = removeModel(value, gridStages(paper, value), 1);
    expect(sameModels(none, start)).toBe(true);
    expect(none).not.toHaveProperty("added_models");
  });

  it("drops a changed model from steps its new provider already runs", () => {
    const both = add(start, opus);
    const value = changeModel(both, gridStages(paper, both), 1, mini);
    expect(value.added_models).toEqual([mini]);
    expect(value.stage_models).toBeUndefined();
  });

  it("forgets choices for steps the workflow lost, and keeps stage choices", () => {
    const value = one(stage(add(start, opus), "plan", 1), "rank", 1);
    const shorter = config({ steps: paper.steps.slice(0, 5) });
    const fitted = fitWorkflow(value, gridStages(shorter, value));
    expect(fitted.step_models).toBeUndefined();
    expect(fitted.stage_models).toEqual({ plan: [1], review: [0, 1] });
    expect(fitWorkflow(value, gridStages(paper, value))).toBe(value);
  });

  it("keeps one editor on an editorial step", () => {
    const editing = config({
      orientation_schema: null,
      steps: [
        step("edit", {
          output_schema: { "x-pipeline-editorial-stage": "edit" },
        }),
      ],
    });
    const stages = gridStages(editing, start);
    const value = addModel(start, stages, opus);
    expect(value.stage_models).toBeUndefined();
    expect(toggleStage(value, stages, "review", 1).stage_models).toEqual({
      review: [1],
    });
  });
});

describe("models set elsewhere", () => {
  const entry = (patch: Partial<RosterEntry>): RosterEntry => ({
    stage: "parallel",
    label: "",
    step_ids: [],
    step_labels: [],
    provider: "codex",
    transport: "cli",
    model: { mode: "pinned", model: "astra" },
    effort: "xhigh",
    source: "review",
    note: null,
    ...patch,
  });

  it("copies a workflow's models onto its steps", () => {
    const value = adoptWorkflowModels(
      start,
      paper,
      [
        entry({ step_ids: ["claims"], step_labels: ["claims"] }),
        entry({ step_ids: ["literature"], step_labels: ["literature"] }),
        entry({
          step_ids: ["literature"],
          step_labels: ["literature"],
          provider: "claude",
          model: { mode: "pinned", model: "opus" },
          effort: "max",
          source: "workflow",
        }),
        entry({
          stage: "merge",
          model: { mode: "pinned", model: "mini" },
          effort: "low",
          source: "workflow",
        }),
        // Only a thinking level, which the backend credits to Settings.
        entry({
          stage: "sequential",
          step_ids: ["rank"],
          step_labels: ["rank"],
          effort: "low",
          source: "settings",
        }),
      ],
      {},
    );
    expect(value.added_models).toEqual([
      opus,
      mini,
      model("codex", "astra", "low"),
    ]);
    expect(runs(value)).toEqual({
      "@plan": [0],
      claims: [0],
      literature: [0, 1],
      [SPECIALISTS]: [0],
      [COMBINE]: [2],
      check: [0],
      rank: [3],
    });
  });

  it("starts from the stages Settings gives a model", () => {
    expect(settingsModels({} as Settings, astra)).toEqual({});
    expect(
      settingsModels(
        {
          preferred_provider: "codex",
          default_orientation_effort_overrides: { codex: "low" },
          default_parallel_agents: ["claude", "codex"],
          default_parallel_model_overrides: {
            "claude:cli": { mode: "pinned", model: "opus" },
          },
          default_parallel_effort_overrides: { "claude:cli": "max" },
          default_sequential_agent: "codex",
          default_merge_agent: "claude",
          default_merge_model_overrides: {
            claude: { mode: "pinned", model: "opus" },
          },
          default_merge_effort_overrides: { claude: "max" },
        } as unknown as Settings,
        astra,
      ),
    ).toEqual({
      added_models: [model("codex", "astra", "low"), opus],
      stage_models: { plan: [1], review: [0, 2] },
      step_models: { [COMBINE]: [2] },
    });
  });

  it("shows the level a workflow's model will really get", () => {
    const value = adoptWorkflowModels(
      start,
      paper,
      [
        entry({
          step_ids: ["literature"],
          step_labels: ["literature"],
          model: { mode: "pinned", model: "mini" },
          effort: "max",
          source: "workflow",
        }),
      ],
      {
        codex: {
          models: [{ id: "mini", supported_efforts: ["low", "high"] }],
          roles: [],
        },
      } as never,
    );
    expect(value.added_models).toEqual([model("codex", "mini", "high")]);
  });

  it("gives a stage's model a level it lists, and a saved tier its model", () => {
    const catalogs = {
      codex: {
        models: [
          { id: "mini", supported_efforts: ["low", "medium", "high"] },
          { id: "astra", supported_efforts: ["low", "high", "max"] },
        ],
        roles: [{ id: "quality", model: "astra" }],
      },
    } as never;
    const settings = (selection: object) =>
      ({
        preferred_provider: "codex",
        default_sequential_model_overrides: { codex: selection },
      }) as unknown as Settings;
    const review = model("codex", "sol", "max");
    // The default model's Max, inherited by a smaller model.
    expect(
      settingsModels(
        settings({ mode: "pinned", model: "mini" }),
        review,
        catalogs,
      ),
    ).toEqual({
      added_models: [model("codex", "mini", "high")],
      stage_models: { check: [1] },
    });
    expect(
      settingsModels(
        settings({ mode: "role", role: "quality" }),
        review,
        catalogs,
      ),
    ).toEqual({
      added_models: [model("codex", "astra", "max")],
      stage_models: { check: [1] },
    });
    // The review's own model isn't a second one, whatever its level.
    expect(
      settingsModels(
        settings({ mode: "pinned", model: "mini" }),
        model("codex", "mini", "max"),
        catalogs,
      ),
    ).toEqual({});
  });
});

describe("fitThinking", () => {
  const catalog = {
    models: [
      {
        id: "mini",
        supported_efforts: ["low", "medium"],
        default_effort: "low",
      },
      { id: "plain", supported_efforts: ["low", "medium"] },
    ],
    roles: [],
  } as never;

  it("keeps a level the model offers and clears one it doesn't", () => {
    expect(
      fitThinking(model("codex", "mini", "medium"), null, catalog).effort,
    ).toBe("medium");
    expect(
      fitThinking(model("codex", "mini", "xhigh"), null, catalog).effort,
    ).toBe("");
    expect(
      fitThinking(model("antigravity", "g", "high"), null, undefined),
    ).toEqual(model("antigravity", "g"));
  });

  it.each([
    ["antigravity", ["low", "medium", "high"]],
    ["local", ["none", "low", "medium", "high"]],
  ])("offers the levels a %s model lists", (provider, supported_efforts) => {
    const listed = { models: [{ id: "g", supported_efforts }], roles: [] };
    expect(thinkingLevels({ provider, model: "g" }, listed as never)).toEqual(
      supported_efforts,
    );
    expect(
      fitThinking(model(provider, "g", "high"), null, listed as never).effort,
    ).toBe("high");
  });

  it("sets a level when the review model's would otherwise carry over", () => {
    expect(fitThinking(model("codex", "mini"), astra, catalog).effort).toBe(
      "low",
    );
    expect(fitThinking(model("codex", "plain"), astra, catalog).effort).toBe(
      "medium",
    );
    expect(fitThinking(model("claude", "opus"), astra, undefined).effort).toBe(
      "",
    );
  });
});
