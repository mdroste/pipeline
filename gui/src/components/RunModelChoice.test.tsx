import { useState } from "react";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import type {
  ModelCatalog,
  RosterEntry,
  RunModelOverrides,
} from "../lib/reviewModelTypes";
import type { PipelineConfig, StepConfig } from "../lib/workflowTypes";
import type { DepsReport, Settings } from "../lib/settingsTypes";
import RunModelChoice from "./RunModelChoice";
import { modelSummary } from "./review-setup/estimateSummary";
import type { ColumnAliases } from "./review-setup/modelColumns";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const settings = {
  preferred_provider: "codex",
  default_model: "",
  default_effort: "",
  default_parallel_agents: [],
  default_parallel_model_overrides: {},
  default_parallel_effort_overrides: {},
  anthropic_api_key: "",
  openai_api_key: "",
  google_api_key: "",
  local_base_url: "http://localhost:11434/v1",
  local_model: "",
  local_api_key: "",
} as unknown as Settings;

function catalog(provider: string): ModelCatalog {
  const models =
    provider === "claude"
      ? [{ id: "claude-opus-5-5", display_name: "Opus 5.5" }]
      : provider === "codex"
        ? [{ id: "gpt-5.6-sol", display_name: "GPT-5.6 Sol" }]
        : [];
  return {
    provider,
    transport: "cli",
    source: "test",
    source_version: "test",
    fetched_at: "2026-11-04T00:00:00Z",
    stale: false,
    default_model: models[0]?.id ?? null,
    models: models.map((model) => ({
      ...model,
      description: "",
      is_default: true,
      supported_efforts: ["high", "max"],
      capabilities: [],
      deprecated: false,
    })),
    roles: [],
  };
}

function step(id: string, patch: Partial<StepConfig> = {}): StepConfig {
  return {
    id,
    label: id,
    prompt: "",
    enabled: true,
    phase: "parallel",
    tools: [],
    agents: [],
    context: { include: [] },
    ...patch,
  };
}

function entry(patch: Partial<RosterEntry>): RosterEntry {
  return {
    stage: "orientation",
    label: "Document bundle preparation",
    step_ids: [],
    step_labels: [],
    provider: "codex",
    transport: "cli",
    model: { mode: "automatic" },
    effort: "",
    source: "default",
    note: null,
    ...patch,
  };
}

/** The backend's list: a Settings exception keeps orientation on ChatGPT. */
function roster(overrides: RunModelOverrides | null): RosterEntry[] {
  const review = overrides?.review;
  const follower = review
    ? {
        provider: review.provider,
        model: review.model
          ? { mode: "pinned" as const, model: review.model }
          : { mode: "automatic" as const },
        effort: review.effort,
        source: "review" as const,
      }
    : { source: "default" as const };
  return [
    overrides?.clear_settings_exceptions
      ? entry(follower)
      : entry({ provider: "codex", source: review ? "settings" : "default" }),
    entry({
      stage: "parallel",
      label: "Parallel steps",
      step_ids: ["review"],
      step_labels: ["Technical"],
      ...follower,
    }),
    entry({
      stage: "fallback",
      label: "Usage-limit backup",
      provider: "codex",
      effort: "high",
      source: "settings",
      note: "Only after a usage limit",
    }),
  ];
}

const calls: Array<RunModelOverrides | null> = [];

function mockWorkflow(
  config: Partial<PipelineConfig>,
  resolveRoster = roster,
  savedSettings = settings,
  getCatalog = catalog,
) {
  calls.length = 0;
  invoke.mockImplementation(
    (
      command: string,
      args?: { provider?: string; runParallelOverrides?: RunModelOverrides },
    ) => {
      if (command === "get_settings")
        return Promise.resolve({ settings: savedSettings, warnings: [] });
      if (command === "get_pipeline_config")
        return Promise.resolve({
          merge: { enabled: true, prompt: "", agents: [] },
          ...config,
        });
      if (command === "get_model_catalog")
        return Promise.resolve(getCatalog(args?.provider ?? "claude"));
      if (command === "get_model_roster") {
        calls.push(args?.runParallelOverrides ?? null);
        return Promise.resolve(
          resolveRoster(args?.runParallelOverrides ?? null),
        );
      }
      return Promise.reject(new Error(`Unexpected command ${command}`));
    },
  );
}

function Harness({
  initial = null,
  disabled = false,
  dependencies,
  localLlmActive,
  onConnectModel,
  onLimits,
  focusModelsKey,
  onColumnAliases,
}: {
  initial?: RunModelOverrides | null;
  disabled?: boolean;
  dependencies?: DepsReport | null;
  localLlmActive?: boolean;
  onConnectModel?: () => void;
  onLimits?: () => void;
  focusModelsKey?: number;
  onColumnAliases?: (aliases: ColumnAliases) => void;
} = {}) {
  const [value, setValue] = useState<RunModelOverrides | null>(initial);
  return (
    <RunModelChoice
      value={value}
      onChange={setValue}
      disabled={disabled}
      dependencies={dependencies}
      localLlmActive={localLlmActive}
      onConnectModel={onConnectModel}
      onLimits={onLimits}
      focusModelsKey={focusModelsKey}
      onColumnAliases={onColumnAliases}
    />
  );
}

const findModel = (name = "Model") =>
  screen.findByRole("button", { name: new RegExp(`^${name}: `) });

/** Opens a model control and picks a model from its menu. */
async function pickModel(
  user: ReturnType<typeof userEvent.setup>,
  control: HTMLElement,
  provider: string,
  model: string | RegExp,
) {
  await user.click(control);
  const group = within(await screen.findByRole("dialog")).getByRole("group", {
    name: provider,
  });
  await user.click(within(group).getByRole("option", { name: model }));
}

async function addModel(
  user: ReturnType<typeof userEvent.setup>,
  provider: string,
  model: string | RegExp,
) {
  await pickModel(
    user,
    await screen.findByRole("button", { name: "Add a model" }),
    provider,
    model,
  );
}

const cell = (row: string, model: string) =>
  screen.getByRole("button", { name: `${row}: ${model}` });

/** Keeps the value and its seed outside the component, as App does. */
function SeededHarness({
  refreshKey,
  onValue,
}: {
  refreshKey: number;
  onValue: (value: RunModelOverrides | null) => void;
}) {
  const [value, setValue] = useState<RunModelOverrides | null>(null);
  const [seed, setSeed] = useState<string | null>(null);
  onValue(value);
  return (
    <RunModelChoice
      value={value}
      onChange={setValue}
      seed={seed}
      onSeed={setSeed}
      refreshKey={refreshKey}
    />
  );
}

describe("following the models in Settings", () => {
  const claudeDefault = {
    ...settings,
    preferred_provider: "claude",
    default_model: "claude-opus-5-5",
  } as Settings;

  it("picks up a new default saved in Settings while the choice is untouched", async () => {
    let value = null as RunModelOverrides | null;
    const onValue = (next: RunModelOverrides | null) => (value = next);
    mockWorkflow({ steps: [step("review")] });
    const view = render(<SeededHarness refreshKey={0} onValue={onValue} />);
    await waitFor(() =>
      expect(value?.review).toEqual({
        provider: "codex",
        model: "",
        effort: "",
      }),
    );

    mockWorkflow({ steps: [step("review")] }, roster, claudeDefault);
    view.rerender(<SeededHarness refreshKey={1} onValue={onValue} />);
    await waitFor(() =>
      expect(value?.review).toEqual({
        provider: "claude",
        model: "claude-opus-5-5",
        effort: "",
      }),
    );
    await waitFor(async () =>
      expect(await findModel()).toHaveTextContent("Opus 5.5"),
    );
  });

  it("keeps a model the user picked when the default changes", async () => {
    const user = userEvent.setup();
    let value = null as RunModelOverrides | null;
    const onValue = (next: RunModelOverrides | null) => (value = next);
    mockWorkflow({ steps: [step("review")] });
    const view = render(<SeededHarness refreshKey={0} onValue={onValue} />);
    await pickModel(user, await findModel(), "ChatGPT", "GPT-5.6 Sol");
    await waitFor(() => expect(value?.review?.model).toBe("gpt-5.6-sol"));

    mockWorkflow({ steps: [step("review")] }, roster, claudeDefault);
    view.rerender(<SeededHarness refreshKey={1} onValue={onValue} />);
    await waitFor(() => expect(calls.length).toBeGreaterThan(0));
    expect(value?.review).toEqual({
      provider: "codex",
      model: "gpt-5.6-sol",
      effort: "",
    });
  });

  it("starts from the models Settings gives single stages, and Reset returns to them", async () => {
    const user = userEvent.setup();
    mockWorkflow({ steps: paper }, roster, {
      ...settings,
      default_sequential_agent: "claude",
      default_sequential_effort_overrides: { "claude:cli": "high" },
    } as Settings);
    render(<Harness />);
    expect(
      await screen.findByRole("button", { name: "Check and rank: Opus 5.5" }),
    ).toHaveAttribute("aria-pressed", "true");
    expect(cell("Review", "Opus 5.5")).toHaveAttribute("aria-pressed", "false");
    expect(
      screen.queryByRole("button", { name: "Reset" }),
    ).not.toBeInTheDocument();
    expect(calls.at(-1)).toMatchObject({
      added_models: [{ provider: "claude", model: "", effort: "high" }],
      stage_models: { check: [1] },
    });
    await user.click(screen.getByRole("button", { name: "Remove Opus 5.5" }));
    expect(screen.queryByRole("table")).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Reset" }));
    expect(calls.at(-1)?.stage_models).toEqual({ check: [1] });
  });
});

/** Two reviewers, then a check and a ranking. */
const paper = [
  step("claims", { label: "Claims" }),
  step("literature", { label: "Literature" }),
  step("check", { label: "Check", phase: "sequential" }),
  step("rank", { label: "Rank", phase: "sequential" }),
];

describe("Review models", () => {
  it("asks for no model when the workflow only runs Pipeline checks", async () => {
    mockWorkflow({
      steps: [step("package", { kind: "analyzer", phase: "sequential" })],
    });
    render(<Harness onConnectModel={vi.fn()} onLimits={vi.fn()} />);
    expect(await screen.findByText("Limits")).toBeVisible();
    expect(screen.queryByText("No models connected.")).toBeNull();
    expect(screen.queryByRole("button", { name: /^Model: / })).toBeNull();
    expect(screen.queryByRole("button", { name: "Add a model" })).toBeNull();
  });

  it("starts with one model and no grid", async () => {
    mockWorkflow({ steps: paper });
    render(<Harness />);
    const control = await findModel();
    await waitFor(() =>
      expect(control).toHaveAccessibleName("Model: GPT-5.6 Sol (auto)"),
    );
    expect(screen.getByRole("heading", { name: "Settings" })).toBeVisible();
    expect(screen.queryByRole("table")).not.toBeInTheDocument();
    await waitFor(() =>
      expect(calls.at(-1)).toEqual({
        review: { provider: "codex", model: "", effort: "" },
        agents: [],
        model_overrides: {},
        effort_overrides: {},
        clear_settings_exceptions: true,
        override_workflow_pins: true,
      }),
    );
  });

  it("sets the model and its thinking level from one control", async () => {
    const user = userEvent.setup();
    mockWorkflow({ steps: paper });
    render(<Harness />);
    const control = await findModel();
    await pickModel(user, control, "Claude", "Opus 5.5");
    // The menu stays open for the new model's thinking level.
    await user.click(screen.getByRole("radio", { name: "Max" }));
    expect(control).toHaveAccessibleName("Model: Opus 5.5 · Max");
    expect(calls.at(-1)?.review).toEqual({
      provider: "claude",
      model: "claude-opus-5-5",
      effort: "max",
    });
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(control).toHaveFocus();
    // Gemini has no thinking level, so its menu closes at once.
    await pickModel(user, control, "Gemini", /.*/);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(calls.at(-1)?.review).toEqual({
      provider: "antigravity",
      model: "",
      effort: "",
    });
  });

  it("adds a model as a second reviewer and shows who does what by stage", async () => {
    const user = userEvent.setup();
    mockWorkflow({ steps: paper });
    render(<Harness />);
    await addModel(user, "Claude", "Opus 5.5");
    const grid = screen.getByRole("table", { name: "Models by stage" });
    expect(
      within(grid)
        .getAllByRole("rowheader")
        .map((row) => row.textContent),
    ).toEqual(["Plan", "Review", "Check and rank"]);
    expect(await findModel("Model 2")).toHaveFocus();
    expect(cell("Review", "Opus 5.5")).toHaveAttribute("aria-pressed", "true");
    expect(cell("Plan", "Opus 5.5")).toHaveAttribute("aria-pressed", "false");
    expect(calls.at(-1)).toMatchObject({
      added_models: [
        { provider: "claude", model: "claude-opus-5-5", effort: "" },
      ],
      stage_models: { review: [0, 1] },
    });
    await user.click(cell("Check and rank", "Opus 5.5"));
    expect(calls.at(-1)?.stage_models).toEqual({ review: [0, 1], check: [1] });
    expect(cell("Check and rank", "GPT-5.6 Sol")).toHaveAttribute(
      "aria-pressed",
      "false",
    );
  });

  it("keeps identical columns distinct for planning, steps, removal and the summary", async () => {
    const user = userEvent.setup();
    const onColumnAliases = vi.fn();
    mockWorkflow({ steps: paper }, roster, {
      ...settings,
      default_model: "gpt-5.6-sol",
    });
    render(<Harness onColumnAliases={onColumnAliases} />);
    await addModel(user, "ChatGPT", "GPT-5.6 Sol");
    const first = "GPT-5.6 Sol · Model 1";
    const second = "GPT-5.6 Sol · Model 2";
    const picker = () => screen.getByRole("button", { name: second });
    expect(picker()).toHaveFocus();
    expect(picker()).toHaveTextContent("Model 2");
    await user.click(cell("Plan", second));
    expect(cell("Plan", first)).toHaveAttribute("aria-pressed", "false");
    expect(cell("Plan", second)).toHaveAttribute("aria-pressed", "true");
    await user.click(screen.getByRole("button", { name: "Review" }));
    expect(cell("Claims", first)).toHaveAttribute("aria-pressed", "true");
    expect(cell("Claims", second)).toHaveAttribute("aria-pressed", "false");
    const model = { mode: "pinned", model: "gpt-5.6-sol" } as const;
    const summary = modelSummary(
      [
        entry({ source: "review", model }),
        entry({
          source: "review",
          stage: "parallel",
          step_ids: ["claims"],
          model,
        }),
      ],
      onColumnAliases.mock.lastCall?.[0],
    );
    expect(summary).toBe(`${second} · ${first}`);
    expect(
      modelSummary(
        [
          entry({
            source: "review",
            model,
            effort: "medium",
            note: "Paper Review uses Medium thinking for planning.",
          }),
        ],
        onColumnAliases.mock.lastCall?.[0],
      ),
    ).toBe(`${second} (medium for planning)`);
    await user.click(screen.getByRole("button", { name: `Remove ${second}` }));
    expect(screen.getByRole("button", { name: "Add a model" })).toHaveFocus();
    expect(calls.at(-1)?.stage_models).toBeUndefined();
    await addModel(user, "ChatGPT", "GPT-5.6 Sol");
    expect(picker()).toHaveFocus();
    expect(cell("Plan", first)).toHaveAttribute("aria-pressed", "true");
    await user.click(picker());
    await user.click(screen.getByRole("radio", { name: "Max" }));
    await user.keyboard("{Escape}");
    expect(cell("Plan", "GPT-5.6 Sol · Default thinking")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(cell("Plan", "GPT-5.6 Sol · Max")).toHaveAttribute(
      "aria-pressed",
      "false",
    );
  });

  it("distinguishes matching names by the actual review connection", async () => {
    const user = userEvent.setup();
    mockWorkflow({ steps: paper }, roster, settings, (provider) => {
      const result = catalog(provider);
      for (const model of result.models) model.display_name = "Shared model";
      return result;
    });
    render(<Harness />);
    await addModel(user, "Claude", "Shared model");
    expect(cell("Plan", "Shared model · ChatGPT")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(cell("Plan", "Shared model · Claude Code")).toHaveAttribute(
      "aria-pressed",
      "false",
    );
    expect(
      screen.getByRole("button", { name: "Shared model · Claude Code" }),
    ).toHaveTextContent("Claude Code");
    expect(
      screen.getByRole("button", { name: "Remove Shared model · Claude Code" }),
    ).toBeVisible();
  });

  it("opens a stage to set one step", async () => {
    const user = userEvent.setup();
    mockWorkflow({ steps: paper });
    render(<Harness />);
    await addModel(user, "Claude", "Opus 5.5");
    const review = screen.getByRole("button", { name: "Review" });
    expect(review).toHaveAttribute("aria-expanded", "false");
    await user.click(review);
    await user.click(cell("Claims", "Opus 5.5"));
    expect(cell("Review", "Opus 5.5")).toHaveAttribute("aria-pressed", "mixed");
    expect(cell("Review", "Opus 5.5")).toHaveTextContent("1 of 2");
    // The last model on a step stays.
    await user.click(cell("Claims", "GPT-5.6 Sol"));
    expect(cell("Claims", "GPT-5.6 Sol")).toHaveAttribute(
      "aria-pressed",
      "true",
    );
    expect(calls.at(-1)?.step_models).toEqual({ literature: [0, 1] });
    // A partly ticked stage takes the model everywhere first.
    await user.click(cell("Review", "Opus 5.5"));
    expect(calls.at(-1)?.stage_models).toEqual({ review: [0, 1] });
    expect(calls.at(-1)?.step_models).toBeUndefined();
  });

  it("stops at three models and returns focus after a removal", async () => {
    const user = userEvent.setup();
    mockWorkflow({ steps: paper });
    render(<Harness />);
    await addModel(user, "Claude", "Opus 5.5");
    await addModel(user, "Gemini", /.*/);
    expect(
      screen.queryByRole("button", { name: "Add a model" }),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Remove Opus 5.5" }));
    expect(screen.getByRole("button", { name: "Add a model" })).toHaveFocus();
    expect(calls.at(-1)).toMatchObject({
      added_models: [{ provider: "antigravity" }],
      stage_models: { review: [0, 1] },
    });
  });

  it("shows the level planning runs at when it is lower than its model's", async () => {
    const user = userEvent.setup();
    mockWorkflow({ steps: paper }, () => [
      entry({
        effort: "medium",
        source: "review",
        note: "Paper Review uses Medium thinking for document bundle preparation when supported.",
      }),
    ]);
    render(<Harness />);
    await addModel(user, "Claude", "Opus 5.5");
    const plan = cell("Plan", "GPT-5.6 Sol");
    await waitFor(() => expect(plan).toHaveTextContent("Medium"));
    await user.hover(plan);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(
      "Paper Review uses Medium thinking for planning the review when supported.",
    );
  });

  it("offers a workflow's own models and applies them when asked", async () => {
    const user = userEvent.setup();
    mockWorkflow(
      {
        steps: paper.map((item) =>
          item.id === "rank" ? { ...item, agents: ["claude"] } : item,
        ),
      },
      (overrides) => [
        entry({
          stage: "sequential",
          step_ids: ["rank"],
          step_labels: ["Rank"],
          ...(overrides?.override_workflow_pins
            ? { source: "review" }
            : {
                provider: "claude",
                model: { mode: "pinned", model: "claude-opus-5-5" },
                effort: "max",
                source: "workflow",
              }),
        }),
      ],
    );
    render(<Harness />);
    const offer = await screen.findByText(
      "This workflow sets its own model for 1 step.",
    );
    expect(await findModel()).toBeVisible();
    await user.click(screen.getByRole("button", { name: "Use it" }));
    await waitFor(() =>
      expect(calls.at(-1)).toMatchObject({
        override_workflow_pins: true,
        added_models: [
          { provider: "claude", model: "claude-opus-5-5", effort: "max" },
        ],
        step_models: { rank: [1] },
      }),
    );
    expect(offer).not.toBeInTheDocument();
  });

  it("drops a step's choice when the workflow no longer has the step", async () => {
    let value = null as RunModelOverrides | null;
    const onValue = (next: RunModelOverrides | null) => (value = next);
    const user = userEvent.setup();
    mockWorkflow({ steps: paper });
    const view = render(<SeededHarness refreshKey={0} onValue={onValue} />);
    await addModel(user, "Claude", "Opus 5.5");
    await user.click(screen.getByRole("button", { name: "Check and rank" }));
    await user.click(cell("Rank", "Opus 5.5"));
    expect(value?.step_models).toEqual({ rank: [1] });
    mockWorkflow({ steps: paper.slice(0, 3) });
    view.rerender(<SeededHarness refreshKey={1} onValue={onValue} />);
    await waitFor(() => expect(value?.step_models).toBeUndefined());
    expect(value?.stage_models).toEqual({ review: [0, 1] });
  });

  it("keeps the PDF choice through Reset and disables edits during preparation", async () => {
    const user = userEvent.setup();
    mockWorkflow({ steps: paper });
    const initial: RunModelOverrides = {
      agents: [],
      model_overrides: {},
      effort_overrides: {},
      extraction_method: "pdftotext",
    };
    const view = render(<Harness initial={initial} />);
    await addModel(user, "Claude", "Opus 5.5");
    await user.click(screen.getByRole("button", { name: "Reset" }));
    expect(calls.at(-1)).toMatchObject({ extraction_method: "pdftotext" });
    expect(calls.at(-1)?.added_models).toBeUndefined();
    view.unmount();
    render(<Harness disabled />);
    expect(await findModel()).toBeDisabled();
    expect(screen.getByRole("button", { name: "Add a model" })).toBeDisabled();
  });

  it("chooses from the menu with the keyboard", async () => {
    const user = userEvent.setup();
    mockWorkflow({ steps: paper });
    render(<Harness />);
    const control = await findModel();
    control.focus();
    await user.keyboard("{Enter}");
    expect(
      screen.getByRole("option", { name: "GPT-5.6 Sol (auto)" }),
    ).toHaveFocus();
    await user.keyboard("{ArrowDown}{Enter}");
    expect(calls.at(-1)?.review?.model).toBe("gpt-5.6-sol");
  });
});

it("keeps failed model resolution visible and retries it", async () => {
  mockWorkflow({ steps: [step("review")] });
  const original = invoke.getMockImplementation()!;
  let failing = true;
  invoke.mockImplementation((command, args) =>
    command === "get_model_roster" && failing
      ? Promise.reject(new Error("model service unavailable"))
      : original(command, args),
  );
  render(<Harness />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "model service unavailable",
  );
  failing = false;
  await userEvent.setup().click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() =>
    expect(screen.queryByRole("alert")).not.toBeInTheDocument(),
  );
  expect(await findModel()).toBeVisible();
});

const disconnected: DepsReport = {
  ready: false,
  deps: [
    {
      name: "Claude CLI",
      found: true,
      cli_auth_status: "signed_out",
      version: "",
      path: "",
      required: false,
      hint: "",
    },
    {
      name: "ChatGPT (reviews)",
      found: true,
      authenticated: false,
      version: "",
      path: "",
      required: false,
      hint: "",
    },
  ],
};

it("replaces disconnected model controls with a concise connection action and recovers when connected", async () => {
  mockWorkflow({ steps: [step("review")] });
  const onConnectModel = vi.fn();
  const { rerender } = render(
    <Harness dependencies={disconnected} onConnectModel={onConnectModel} />,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "No models connected",
  );
  expect(
    screen.queryByRole("button", { name: /^Model: / }),
  ).not.toBeInTheDocument();
  await userEvent
    .setup()
    .click(screen.getByRole("button", { name: "Connect a model" }));
  expect(onConnectModel).toHaveBeenCalledOnce();
  expect(calls.at(-1)?.clear_settings_exceptions).toBe(true);
  rerender(
    <Harness
      dependencies={{
        ...disconnected,
        deps: disconnected.deps.map((dep) =>
          dep.name === "ChatGPT (reviews)"
            ? { ...dep, authenticated: true }
            : dep,
        ),
      }}
      onConnectModel={onConnectModel}
    />,
  );
  expect(screen.queryByText("No models connected.")).not.toBeInTheDocument();
  expect(await findModel()).toBeVisible();
});

it("lists providers that are not connected without their models", async () => {
  mockWorkflow({ steps: [step("review")] });
  render(
    <Harness
      dependencies={{
        ...disconnected,
        deps: disconnected.deps.map((dep) =>
          dep.name === "ChatGPT (reviews)"
            ? { ...dep, authenticated: true }
            : dep,
        ),
      }}
    />,
  );
  await userEvent.setup().click(await findModel());
  const claude = screen.getByRole("group", { name: "Claude" });
  expect(claude).toHaveTextContent("Not connected");
  expect(within(claude).queryByRole("option")).not.toBeInTheDocument();
});

it.each([
  ["pending readiness", settings, null, false],
  [
    "a saved Gemini API key",
    { ...settings, google_api_key: "test-key" },
    disconnected,
    false,
  ],
  [
    "a ready local model",
    { ...settings, local_model: "test-local" },
    {
      ...disconnected,
      deps: [...disconnected.deps, { name: "Local LLM server", found: true }],
    } as DepsReport,
    true,
  ],
] as const)(
  "does not claim no connections with %s",
  async (_, savedSettings, dependencies, localLlmActive) => {
    mockWorkflow({ steps: [step("review")] }, roster, savedSettings);
    render(
      <Harness dependencies={dependencies} localLlmActive={localLlmActive} />,
    );
    expect(await findModel()).toBeVisible();
    expect(screen.queryByText("No models connected.")).not.toBeInTheDocument();
  },
);

it("shows limits on their own row and links to Settings", async () => {
  const user = userEvent.setup();
  mockWorkflow({ steps: [step("review")] }, roster, {
    ...settings,
    review_max_cost_usd: 5,
    review_max_calls: 200,
  });
  const onLimits = vi.fn();
  render(<Harness onLimits={onLimits} />);
  const limits = await screen.findByRole("button", { name: /^Limits/ });
  expect(limits).toHaveTextContent("200 calls");
  await user.click(limits);
  expect(limits).toHaveAttribute("aria-expanded", "true");
  const facts = screen.getByRole("region", { name: /^Limits/ });
  expect(facts).toHaveTextContent("Model calls200");
  expect(facts).toHaveTextContent("MinutesNo limit");
  await user.click(screen.getByRole("button", { name: "Change in Settings" }));
  expect(onLimits).toHaveBeenCalledOnce();
});

it("moves focus to the model control when asked", async () => {
  mockWorkflow({ steps: [step("review")] });
  render(<Harness focusModelsKey={1} />);
  const control = await findModel();
  await waitFor(() => expect(control).toHaveFocus());
});
