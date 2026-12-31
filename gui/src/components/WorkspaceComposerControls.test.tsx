import { fireEvent, render, screen, within } from "@testing-library/react";
import type { ComponentProps } from "react";
import { describe, expect, it, vi } from "vitest";
import WorkspaceComposerControls, {
  claudeUsageLine,
} from "./WorkspaceComposerControls";
import { openChatgptUsage } from "../lib/chatgptNotes";
import type { WorkspaceModel } from "../lib/workbench/runtimeTypes";

vi.mock("../lib/workbench/workspaceClient", () => ({ workspaceClient: {} }));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: {},
}));
vi.mock("../lib/workbench/harnessClient", () => ({ harnessClient: {} }));
vi.mock("../lib/workbench/researchClient", () => ({ researchClient: {} }));
vi.mock("../lib/workbench/executionClient", () => ({ executionClient: {} }));
vi.mock("../lib/workbench/recipeClient", () => ({ recipeClient: {} }));
vi.mock("../lib/workbench/releaseClient", () => ({ releaseClient: {} }));
vi.mock("../lib/workbench/runtimeClient", () => ({ runtimeClient: {} }));
vi.mock("../lib/chatgptNotes", () => ({ openChatgptUsage: vi.fn() }));

const models: WorkspaceModel[] = [
  {
    id: "example",
    model: "example",
    displayName: "Example",
    description: "Careful reasoning for research",
    isDefault: true,
    defaultReasoningEffort: "medium",
    supportedReasoningEfforts: [
      { reasoningEffort: "medium", description: "Balanced speed and depth" },
      { reasoningEffort: "high", description: "High" },
    ],
  },
];
const open = () =>
  fireEvent.click(screen.getByRole("button", { name: /^Model and thinking/ }));
const access = (
  over: Partial<
    ComponentProps<typeof WorkspaceComposerControls>["access"]
  > = {},
) => ({
  assistant: "ChatGPT",
  reviews: true,
  approvalMode: "ask" as const,
  savedMode: null,
  inheritedMode: "edit" as const,
  inProject: true,
  onAccessChange: vi.fn(),
  ...over,
});

it.each(["codex", "claude"] as const)(
  "offers automatic review for %s in the combined menu",
  (runtime) => {
    const onAccessChange = vi.fn();
    const view = render(
      <WorkspaceComposerControls
        layout="combined"
        models={models}
        model=""
        effort=""
        disabled={false}
        onChange={vi.fn()}
        runtime={runtime}
        access={access({ onAccessChange })}
      />,
    );
    open();
    const levels = within(screen.getByRole("listbox", { name: "Access" }));
    fireEvent.click(levels.getByRole("option", { name: /^Automatic review/ }));
    expect(onAccessChange).toHaveBeenCalledWith("review");
    view.rerender(
      <WorkspaceComposerControls
        layout="combined"
        models={models}
        model=""
        effort=""
        disabled={false}
        onChange={vi.fn()}
        runtime="openai-api"
        access={access({ reviews: false, onAccessChange })}
      />,
    );
    // API connections have no reviewer of their own.
    expect(
      within(screen.getByRole("listbox", { name: "Access" }))
        .getAllByRole("option")
        .map((option) => option.getAttribute("data-label")),
    ).toEqual(["Read only", "Ask before changes", "Work freely"]);
  },
);

it("offers only supported efforts and resets effort when changing model", () => {
  const change = vi.fn();
  const view = render(
    <WorkspaceComposerControls
      layout="combined"
      models={models}
      model=""
      effort=""
      disabled={false}
      onChange={change}
    />,
  );
  expect(
    screen.getByRole("button", {
      name: "Model and thinking: ChatGPT plan · Auto",
    }),
  ).toBeInTheDocument();
  open();
  expect(screen.getByRole("option", { name: /Automatic/ })).toHaveAttribute(
    "aria-selected",
    "true",
  );
  expect(screen.getByRole("combobox", { name: "Thinking" })).toBeDisabled();
  const example = screen.getByRole("option", { name: /Example/ });
  fireEvent.mouseEnter(example);
  expect(screen.getByText("Careful reasoning for research")).toBeVisible();
  expect(example).toHaveTextContent("Default");
  fireEvent.click(example);
  expect(change).toHaveBeenLastCalledWith("example", "");
  view.rerender(
    <WorkspaceComposerControls
      layout="combined"
      models={models}
      model="example"
      effort=""
      disabled={false}
      onChange={change}
    />,
  );
  // Thinking stays in reach after a model is chosen.
  const thinking = screen.getByRole("combobox", { name: "Thinking" });
  expect(thinking).toHaveTextContent("Default · Medium");
  fireEvent.click(thinking);
  expect(
    within(screen.getByRole("listbox", { name: "Thinking" }))
      .getAllByRole("option")
      .map((option) => option.getAttribute("data-label")),
  ).toEqual(["Default · Medium", "Medium", "High"]);
  expect(
    screen.getByRole("button", {
      name: "Model and thinking: ChatGPT plan · Example · Medium",
    }),
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("option", { name: "High" }));
  expect(change).toHaveBeenLastCalledWith("example", "high");
  fireEvent.click(screen.getByRole("option", { name: /Example/ }));
  expect(change).toHaveBeenCalledTimes(2);
});

it("describes the chosen level and moves between models with the keyboard", () => {
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={models}
      model="example"
      effort="medium"
      disabled={false}
      onChange={vi.fn()}
    />,
  );
  open();
  expect(screen.getByText("Careful reasoning for research")).toBeVisible();
  expect(screen.getByRole("option", { name: /Example/ })).toHaveFocus();
  fireEvent.keyDown(screen.getByRole("listbox", { name: "Model" }), {
    key: "ArrowUp",
  });
  expect(screen.getByRole("option", { name: /Automatic/ })).toHaveFocus();
});

it("shows saved unavailable settings without silently selecting replacements", () => {
  const change = vi.fn();
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={models}
      model="removed-model"
      effort="ultra"
      disabled={false}
      onChange={change}
    />,
  );
  expect(
    screen.getByRole("button", {
      name: "Model and thinking: ChatGPT plan · removed-model · Ultra",
    }),
  ).toHaveAttribute("data-warning", "true");
  open();
  const removed = screen.getByRole("option", { name: /removed-model/ });
  expect(removed).toHaveAttribute("aria-selected", "true");
  expect(removed).toHaveTextContent("Unavailable");
  const unavailable = screen.getByRole("combobox", { name: "Thinking" });
  expect(unavailable).toHaveTextContent("Ultra · unavailable");
  expect(unavailable).toBeDisabled();
  expect(change).not.toHaveBeenCalled();
});

it("explains why choices are locked while the assistant works", () => {
  const change = vi.fn();
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={models}
      model="example"
      effort=""
      disabled
      onChange={change}
    />,
  );
  open();
  expect(screen.getByRole("note")).toHaveTextContent(
    "Wait for the answer to finish before changing these settings.",
  );
  fireEvent.click(screen.getByRole("option", { name: /Automatic/ }));
  expect(screen.getByRole("combobox", { name: "Thinking" })).toBeDisabled();
  expect(change).not.toHaveBeenCalled();
});

it("says when the ChatGPT plan is in use and links to its usage", async () => {
  const load = vi.fn().mockResolvedValue({
    status: "chatgpt",
    email: "researcher@example.edu",
    planType: null,
    unsupportedAccountType: null,
    requiresOpenaiAuth: true,
  });
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={models}
      model=""
      effort=""
      disabled={false}
      onChange={vi.fn()}
      loadAccount={load}
    />,
  );
  expect(load).not.toHaveBeenCalled();
  open();
  expect(await screen.findByText("Using ChatGPT plan")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Manage usage" }));
  expect(openChatgptUsage).toHaveBeenCalledOnce();
});

it("offers Claude subscription mode and hides ChatGPT account information", async () => {
  const change = vi.fn();
  const load = vi.fn();
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={[]}
      model=""
      effort=""
      disabled={false}
      onChange={vi.fn()}
      runtime="claude"
      onRuntimeChange={change}
      loadAccount={load}
    />,
  );
  open();
  expect(
    screen.getByRole("combobox", { name: "Connection" }),
  ).toHaveTextContent("Claude plan");
  fireEvent.click(screen.getByRole("combobox", { name: "Connection" }));
  expect(load).not.toHaveBeenCalled();
  fireEvent.click(screen.getByRole("option", { name: "ChatGPT plan" }));
  expect(change).toHaveBeenCalledWith("codex");
});

it("shows Claude usage once Claude Code has reported it", async () => {
  const usage = vi.fn().mockResolvedValue({
    status: "allowed_warning",
    resetsAt: null,
    rateLimitType: "five_hour",
    usedPercent: 82.4,
    isUsingOverage: false,
    observedAt: Date.now(),
  });
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={[]}
      model=""
      effort=""
      disabled={false}
      onChange={vi.fn()}
      runtime="claude"
      loadClaudeUsage={usage}
    />,
  );
  expect(usage).not.toHaveBeenCalled();
  open();
  fireEvent.click(await screen.findByText("Claude usage"));
  expect(
    await screen.findByText(
      /^18% of your 5-hour limit left · as of \d{1,2}:\d{2}/,
    ),
  ).toBeVisible();
});

it("explains when Claude has not reported usage yet", async () => {
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={[]}
      model=""
      effort=""
      disabled={false}
      onChange={vi.fn()}
      runtime="claude"
      loadClaudeUsage={vi.fn().mockResolvedValue(null)}
    />,
  );
  open();
  await screen.findByText(/Usage will appear after Claude’s next answer/);
});

it("summarizes Claude usage reports without inventing percentages", () => {
  const now = 1_000_000_000_000;
  const report = {
    status: "allowed" as const,
    resetsAt: null,
    rateLimitType: null,
    usedPercent: null,
    isUsingOverage: false,
    observedAt: now,
  };
  expect(claudeUsageLine(null, now)).toBeNull();
  expect(claudeUsageLine(report, now)).toBe("Within your usage limit");
  expect(
    claudeUsageLine(
      { ...report, status: "allowed_warning", rateLimitType: "seven_day" },
      now,
    ),
  ).toBe("Approaching your weekly usage limit");
  expect(claudeUsageLine({ ...report, status: "rejected" }, now)).toBe(
    "Usage limit reached",
  );
  expect(claudeUsageLine({ ...report, isUsingOverage: true }, now)).toBe(
    "Using extra usage",
  );
  // A window that has already reset makes the report stale.
  expect(
    claudeUsageLine({ ...report, resetsAt: now / 1000 - 60 }, now),
  ).toBeNull();
});

it("shows each Claude window with its own observation time", async () => {
  const report = {
    status: "allowed",
    resetsAt: null,
    rateLimitType: "five_hour",
    usedPercent: 40,
    isUsingOverage: false,
    observedAt: Date.now(),
  };
  const weekly = {
    ...report,
    rateLimitType: "seven_day",
    usedPercent: 10,
    observedAt: Date.now() - 48 * 3600_000,
  };
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={[]}
      model=""
      effort=""
      disabled={false}
      onChange={vi.fn()}
      runtime="claude"
      loadClaudeUsage={vi
        .fn()
        .mockResolvedValue({ ...report, windows: [report, weekly] })}
    />,
  );
  open();
  await screen.findByText(/^60% of your 5-hour limit left · as of \d/);
  fireEvent.click(screen.getByText("Claude usage"));
  // An older report names its day too.
  expect(
    screen.getByText(/^90% of your weekly limit left · as of \w+ \d/),
  ).toBeVisible();
});

it("offers API and custom connections with an editable model ID", () => {
  const change = vi.fn();
  const runtimeChange = vi.fn();
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={[]}
      model="custom-model"
      effort=""
      disabled={false}
      runtime="local"
      onChange={change}
      onRuntimeChange={runtimeChange}
    />,
  );
  fireEvent.click(screen.getByRole("button", { name: /Model and thinking/ }));
  fireEvent.click(screen.getByRole("combobox", { name: "Connection" }));
  for (const name of [
    "OpenAI API key",
    "Anthropic API key",
    "Gemini API key",
    "Local or custom server",
  ]) {
    expect(screen.getByRole("option", { name })).toBeInTheDocument();
  }
  fireEvent.click(screen.getByRole("option", { name: "OpenAI API key" }));
  expect(runtimeChange).toHaveBeenCalledWith("openai-api");
  const field = screen.getByRole("textbox", { name: "Model ID" });
  fireEvent.change(field, { target: { value: "another" } });
  fireEvent.change(field, { target: { value: "another-model " } });
  // Typing alone saves nothing: each save writes the conversation.
  expect(change).not.toHaveBeenCalled();
  fireEvent.blur(field);
  expect(change).toHaveBeenCalledOnce();
  expect(change).toHaveBeenCalledWith("another-model", "");
  expect(screen.queryByText(/No longer offered/)).not.toBeInTheDocument();
});

it("saves a typed model ID on Enter and when the picker closes", () => {
  const change = vi.fn();
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={[]}
      model="custom-model"
      effort=""
      disabled={false}
      runtime="openai-api"
      onChange={change}
    />,
  );
  const trigger = screen.getByRole("button", { name: /Model and thinking/ });
  fireEvent.click(trigger);
  let field = screen.getByRole("textbox", { name: "Model ID" });
  field.focus();
  fireEvent.change(field, { target: { value: "gpt-next" } });
  fireEvent.keyDown(field, { key: "Enter" });
  expect(change).toHaveBeenCalledExactlyOnceWith("gpt-next", "");
  change.mockClear();
  field = screen.getByRole("textbox", { name: "Model ID" });
  fireEvent.change(field, { target: { value: "gpt-other" } });
  fireEvent.click(trigger);
  expect(
    screen.queryByRole("textbox", { name: "Model ID" }),
  ).not.toBeInTheDocument();
  expect(change).toHaveBeenCalledExactlyOnceWith("gpt-other", "");
});

it("filters long catalogs and keeps keyboard selection and dismissal usable", () => {
  const change = vi.fn();
  const catalog = Array.from({ length: 20 }, (_, i) => ({
    ...models[0],
    id: `model-${i}`,
    model: `model-${i}`,
    displayName: `Model ${i}`,
  }));
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={catalog}
      model="model-0"
      effort="high"
      disabled={false}
      onChange={change}
    />,
  );
  open();
  const search = screen.getByRole("textbox", { name: "Search models" });
  fireEvent.change(search, { target: { value: "model-19" } });
  expect(
    within(screen.getByRole("listbox", { name: "Model" })).getAllByRole(
      "option",
    ),
  ).toHaveLength(1);
  fireEvent.keyDown(search, { key: "ArrowDown" });
  const result = screen.getByRole("option", { name: /Model 19/ });
  expect(result).toHaveFocus();
  fireEvent.keyDown(result, { key: "Enter" });
  expect(change).toHaveBeenLastCalledWith("model-19", "");
  fireEvent.change(search, { target: { value: "no-match" } });
  expect(screen.getByRole("status")).toHaveTextContent("No matches.");
  fireEvent.keyDown(search, { key: "Escape" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: /^Model and thinking/ }),
  ).toHaveFocus();
  open();
  expect(screen.getByRole("textbox", { name: "Search models" })).toHaveValue(
    "",
  );
});

it("closes only the thinking menu on Escape and restores its focus", () => {
  render(
    <WorkspaceComposerControls
      layout="combined"
      models={models}
      model="example"
      effort="medium"
      disabled={false}
      onChange={vi.fn()}
    />,
  );
  open();
  fireEvent.click(screen.getByRole("combobox", { name: "Thinking" }));
  expect(screen.getByText("Balanced speed and depth")).toBeVisible();
  fireEvent.keyDown(screen.getByRole("listbox", { name: "Thinking" }), {
    key: "Escape",
  });
  expect(
    screen.getByRole("dialog", { name: "Model and thinking" }),
  ).toBeVisible();
  expect(screen.getByRole("combobox", { name: "Thinking" })).toHaveFocus();
});

it.each(["combined", "separate"] as const)(
  "keeps full access visible before opening the %s selector, even while locked",
  (layout) => {
    const renderControls = (props: ReturnType<typeof access>) => (
      <WorkspaceComposerControls
        layout={layout}
        models={models}
        model=""
        effort=""
        disabled
        onChange={vi.fn()}
        access={props}
      />
    );
    const { rerender } = render(renderControls(access()));
    for (const [props, label] of [
      [access(), "Ask before changes"],
      [access({ savedMode: "inspect", approvalMode: "sandbox" }), "Read only"],
      [access({ approvalMode: "auto" }), "Automatic review"],
      [access({ approvalMode: "sandbox" }), "Work freely"],
      [access({ inheritedMode: null, approvalMode: "sandbox" }), "Access"],
    ] as const) {
      rerender(renderControls(props));
      const chip = screen.getByRole("button", {
        name: new RegExp(`${label}$`),
      });
      expect(within(chip).getByText(label)).toBeVisible();
      expect(screen.getByText("ChatGPT plan · Auto")).toBeVisible();
      expect(chip).toHaveAttribute("aria-expanded", "false");
    }
  },
);

describe("separate selectors", () => {
  it("holds thinking inside the model selector and access in its own", () => {
    const change = vi.fn();
    const onAccessChange = vi.fn();
    const view = render(
      <WorkspaceComposerControls
        models={models}
        model=""
        effort=""
        disabled={false}
        onChange={change}
        access={access({ onAccessChange })}
      />,
    );
    expect(
      screen.queryByRole("button", { name: /^Model and thinking/ }),
    ).toBeNull();
    expect(screen.queryByRole("button", { name: /thinking$/ })).toBeNull();
    const model = screen.getByRole("button", {
      name: "Model: ChatGPT plan · Auto",
    });
    fireEvent.click(model);
    const dialog = screen.getByRole("dialog", { name: "Model and thinking" });
    expect(within(dialog).queryByText("Access")).toBeNull();
    expect(
      within(dialog).getByRole("combobox", { name: "Thinking" }),
    ).toBeDisabled();
    fireEvent.click(screen.getByRole("option", { name: /Example/ }));
    expect(change).toHaveBeenLastCalledWith("example", "");

    view.rerender(
      <WorkspaceComposerControls
        models={models}
        model="example"
        effort=""
        disabled={false}
        onChange={change}
        access={access({ onAccessChange })}
      />,
    );
    // The chip names the model and its thinking together.
    expect(
      screen.getByRole("button", { name: "Model: Example · Medium" }),
    ).toBeInTheDocument();
    const thinking = screen.getByRole("combobox", { name: "Thinking" });
    expect(thinking).toHaveTextContent("Default · Medium");
    fireEvent.click(thinking);
    fireEvent.click(screen.getByRole("option", { name: /^High/ }));
    expect(change).toHaveBeenLastCalledWith("example", "high");
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });

    const chip = screen.getByRole("button", {
      name: "Access: Ask before changes",
    });
    fireEvent.click(chip);
    const levels = screen.getByRole("listbox", { name: "Access" });
    expect(
      within(levels)
        .getAllByRole("option")
        .map((option) => option.getAttribute("data-label")),
    ).toEqual([
      "Read only",
      "Ask before changes",
      "Automatic review",
      "Work freely",
    ]);
    expect(
      within(levels).getByText(
        "Edits files and runs allowed commands without asking.",
      ),
    ).toBeVisible();
    fireEvent.click(
      within(levels).getByRole("option", { name: /Work freely/ }),
    );
    expect(onAccessChange).toHaveBeenCalledWith("free");
    expect(chip).toHaveFocus();
  });

  it("names the level a saved access mode sets and offers the project’s again", () => {
    const onAccessChange = vi.fn();
    render(
      <WorkspaceComposerControls
        models={models}
        model=""
        effort=""
        disabled={false}
        onChange={vi.fn()}
        runtime="claude"
        access={access({
          assistant: "Claude",
          approvalMode: "sandbox",
          savedMode: "inspect",
          onAccessChange,
        })}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "Access: Read only" }));
    fireEvent.click(
      screen.getByRole("button", { name: "Use the project’s access" }),
    );
    expect(onAccessChange).toHaveBeenCalledWith("inherit");
  });

  it("names inherited access before the menu opens and rereads it on opening", () => {
    const onOpen = vi.fn();
    const controls = (inheritedMode: "inspect" | "edit" | null) => (
      <WorkspaceComposerControls
        models={models}
        model=""
        effort=""
        disabled={false}
        onChange={vi.fn()}
        runtime="claude"
        access={access({
          assistant: "Claude",
          approvalMode: "sandbox",
          inheritedMode,
          onOpen,
        })}
      />
    );
    const view = render(controls("inspect"));
    const chip = screen.getByRole("button", { name: "Access: Read only" });
    expect(onOpen).not.toHaveBeenCalled();
    fireEvent.click(chip);
    expect(onOpen).toHaveBeenCalledOnce();
    expect(screen.getByRole("option", { name: /^Read only/ })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    // The project's access changed while the conversation was open.
    view.rerender(controls("edit"));
    expect(chip).toHaveAccessibleName("Access: Work freely");
    // Unknown access names no level.
    view.rerender(controls(null));
    expect(chip).toHaveAccessibleName("Access");
    expect(chip).toHaveTextContent("Access");
    expect(
      screen
        .getAllByRole("option")
        .filter((option) => option.getAttribute("aria-selected") === "true"),
    ).toHaveLength(0);
  });

  it("explains why thinking cannot be set while the model is automatic", () => {
    render(
      <WorkspaceComposerControls
        models={models}
        model=""
        effort=""
        disabled={false}
        onChange={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: /^Model:/ }));
    expect(
      screen.getByRole("dialog", { name: "Model and thinking" }),
    ).toHaveTextContent("Choose a model to set a level.");
    expect(screen.getByRole("combobox", { name: "Thinking" })).toBeDisabled();
  });

  it("flags a saved level the model no longer offers", () => {
    render(
      <WorkspaceComposerControls
        models={models}
        model="example"
        effort="ultra"
        disabled={false}
        onChange={vi.fn()}
      />,
    );
    const chip = screen.getByRole("button", { name: "Model: Example · Ultra" });
    expect(chip).toHaveAttribute("data-warning", "true");
    fireEvent.click(chip);
    expect(
      screen.getByRole("combobox", { name: "Thinking" }),
    ).toHaveTextContent("Ultra · unavailable");
  });

  it("locks every selector’s choices while the assistant works", () => {
    const change = vi.fn();
    const onAccessChange = vi.fn();
    render(
      <WorkspaceComposerControls
        models={models}
        model="example"
        effort=""
        disabled
        onChange={change}
        runtime="claude"
        access={access({
          assistant: "Claude",
          approvalMode: "sandbox",
          onAccessChange,
        })}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: /^Model:/ }));
    fireEvent.click(screen.getByRole("option", { name: /Automatic/ }));
    expect(
      screen.getByRole("dialog", { name: "Model and thinking" }),
    ).toBeVisible();
    expect(screen.getByRole("note")).toHaveTextContent(
      "Wait for the answer to finish before changing these settings.",
    );
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    fireEvent.click(
      screen.getByRole("button", { name: "Access: Work freely" }),
    );
    expect(screen.getByRole("option", { name: /^Read only/ })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    fireEvent.click(screen.getByRole("option", { name: /^Read only/ }));
    expect(change).not.toHaveBeenCalled();
    expect(onAccessChange).not.toHaveBeenCalled();
  });

  it("clears saved approvals from Access and keeps reading and editing for API connections", async () => {
    const clear = vi.fn().mockResolvedValue(undefined);
    const view = render(
      <WorkspaceComposerControls
        models={[]}
        model=""
        effort=""
        disabled={false}
        onChange={vi.fn()}
        runtime="claude"
        access={access({ assistant: "Claude", onClearApprovals: clear })}
      />,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "Access: Ask before changes" }),
    );
    expect(
      screen.getByText(
        /^Asks before changing project files or running commands you haven’t tested\. Edits to a review copy aren’t asked about/,
      ),
    ).toBeVisible();
    fireEvent.click(
      screen.getByRole("button", { name: "Clear saved approvals" }),
    );
    expect(await screen.findByRole("status")).toHaveTextContent(
      "Saved approvals cleared.",
    );
    expect(clear).toHaveBeenCalledTimes(1);
    view.rerender(
      <WorkspaceComposerControls
        models={[]}
        model=""
        effort=""
        disabled={false}
        onChange={vi.fn()}
        runtime="anthropic-api"
        access={access({ assistant: "Claude", reviews: false })}
      />,
    );
    expect(
      screen.getByRole("button", { name: "Access: Ask before changes" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Model: Anthropic API key · Auto" }),
    ).toBeInTheDocument();
  });

  it("reads usage only when the model selector opens", async () => {
    const usage = vi.fn().mockResolvedValue(null);
    render(
      <WorkspaceComposerControls
        models={[]}
        model=""
        effort=""
        disabled={false}
        onChange={vi.fn()}
        runtime="claude"
        loadClaudeUsage={usage}
        access={access({ assistant: "Claude" })}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: /^Access:/ }));
    expect(usage).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: /^Model:/ }));
    await screen.findByText(/Usage will appear after Claude’s next answer/);
    expect(usage).toHaveBeenCalledTimes(1);
  });
});
