import { describe, it, expect, vi, beforeEach } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import WorkflowPanel from "./WorkflowPanel";
import type { PipelineConfig, ProfileSummary } from "../lib/workflowTypes";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

function makeConfig(): PipelineConfig {
  return {
    steps: [
      {
        id: "contribution",
        label: "Contribution",
        prompt: "",
        enabled: true,
        phase: "parallel",
        tools: [],
        agents: ["claude", "antigravity"],
        context: { include: [{ kind: "primary", parts: ["text", "source"] }] },
      },
      {
        id: "technical",
        label: "Technical",
        prompt: "",
        enabled: false,
        phase: "parallel",
        tools: [],
        agents: ["claude"],
        context: { include: [{ kind: "primary", parts: ["text", "source"] }] },
      },
      {
        id: "consolidate",
        label: "Consolidate Issues",
        prompt: "",
        enabled: true,
        phase: "sequential",
        tools: [],
        agents: ["claude"],
        context: {
          include: [{ kind: "step", step: "contribution", parts: ["report"] }],
        },
      },
      {
        id: "validate",
        label: "Validate Feedback",
        prompt: "",
        enabled: true,
        phase: "sequential",
        tools: [],
        agents: ["claude"],
        context: {
          include: [{ kind: "step", step: "consolidate", parts: ["report"] }],
        },
      },
    ],
    merge: { enabled: true, prompt: "", agents: ["claude"] },
    use_orientation: true,
    orientation_prompt: "",
    extraction: { method: "" },
    parallel_context_template: "",
  };
}

const profiles: ProfileSummary[] = [
  {
    id: "auto-paper-review",
    name: "Paper Review",
    step_count: 5,
    builtin: true,
  },
  { id: "slide-review", name: "Slide Review", step_count: 5, builtin: true },
  { id: "deep", name: "Paper Review (Full)", step_count: 3, builtin: false },
  { id: "quick", name: "Paper Review (Quick)", step_count: 2, builtin: false },
];

function mockLoad(config: PipelineConfig, active = "deep") {
  invoke.mockImplementation((cmd: string) => {
    if (cmd === "get_pipeline_config") return Promise.resolve(config);
    if (cmd === "list_profiles") return Promise.resolve(profiles);
    if (cmd === "get_active_profile") return Promise.resolve(active);
    if (cmd === "switch_profile") return Promise.resolve(config);
    return Promise.reject(new Error(`unexpected command: ${cmd}`));
  });
}

function renderPanel(
  overrides: Partial<React.ComponentProps<typeof WorkflowPanel>> = {},
) {
  return render(
    <WorkflowPanel
      disabled={false}
      onConfigure={() => {}}
      onProfileChange={() => {}}
      refreshKey={0}
      {...overrides}
    />,
  );
}

async function chooseDesignAction(
  user: ReturnType<typeof userEvent.setup>,
  name: string | RegExp,
) {
  await user.click(
    await screen.findByRole("button", { name: "Workflow actions" }),
  );
  await user.click(screen.getByRole("menuitem", { name }));
}

describe("WorkflowPanel", () => {
  beforeEach(() => {
    invoke.mockReset();
  });

  it("renders the profile selector with the active profile selected", async () => {
    mockLoad(makeConfig());
    renderPanel();

    const select = await screen.findByRole("combobox", {
      name: "Workflow",
    });
    expect(select).toHaveAttribute("data-value", "deep");
    await userEvent.setup().click(select);
    expect(
      screen.getByRole("option", { name: "Paper Review (Full)" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("option", { name: "Paper Review (Quick)" }),
    ).toBeInTheDocument();
  });

  it("keeps a saved workflow that needs repair in the list, with its reason", async () => {
    invoke.mockImplementation((cmd: string) => {
      if (cmd === "get_pipeline_config") return Promise.resolve(makeConfig());
      if (cmd === "list_profiles")
        return Promise.resolve([
          ...profiles,
          {
            id: "old-copy",
            name: "Old copy",
            step_count: 4,
            builtin: false,
            invalid: "Profile 'old-copy' is invalid: stale contract",
          },
        ]);
      if (cmd === "get_active_profile") return Promise.resolve("old-copy");
      return Promise.reject(new Error(`unexpected command: ${cmd}`));
    });
    renderPanel();
    await userEvent.setup().click(await screen.findByRole("combobox"));
    expect(
      await screen.findByRole("option", { name: "Old copy (needs repair)" }),
    ).toBeInTheDocument();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "stale contract",
    );
  });

  it("shows workflow outcomes without the input and step-count summary", async () => {
    mockLoad(makeConfig());
    renderPanel();

    await screen.findByRole("combobox");
    expect(screen.queryByText(/steps.*the full plan/)).not.toBeInTheDocument();
    // No per-step rows or toggles: the plan preview owns that.
    expect(screen.queryByText("Contribution")).not.toBeInTheDocument();
    await userEvent
      .setup()
      .click(screen.getByRole("button", { name: "Workflow actions" }));
    expect(
      screen.getByRole("button", { name: "Compare workflows" }),
    ).toBeVisible();
    expect(
      screen.getByRole("menuitem", { name: "Edit workflow" }),
    ).toBeVisible();
    expect(screen.queryByText(/configured steps/)).not.toBeInTheDocument();
    expect(screen.queryByText(/Paper or LaTeX source/)).not.toBeInTheDocument();
  });

  it("switches profile via switch_profile and notifies the parent", async () => {
    mockLoad(makeConfig());
    const onProfileChange = vi.fn();
    renderPanel({ onProfileChange });

    const select = await screen.findByRole("combobox");
    const user = userEvent.setup();
    await user.click(select);
    await user.click(
      screen.getByRole("option", { name: "Paper Review (Quick)" }),
    );

    await waitFor(() => {
      expect(invoke).toHaveBeenCalledWith("switch_profile", { id: "quick" });
      expect(onProfileChange).toHaveBeenCalledTimes(1);
    });
    expect(screen.getByRole("combobox")).toHaveAttribute("data-value", "quick");
  });

  it("keeps the picker and the current workflow when a switch fails", async () => {
    mockLoad(makeConfig());
    const load = invoke.getMockImplementation()!;
    invoke.mockImplementation((cmd: string, args: unknown) =>
      cmd === "switch_profile"
        ? Promise.reject(new Error("profile is locked"))
        : load(cmd, args),
    );
    const onProfileChange = vi.fn();
    renderPanel({ onProfileChange });

    const select = await screen.findByRole("combobox");
    const user = userEvent.setup();
    await user.click(select);
    await user.click(
      screen.getByRole("option", { name: "Paper Review (Quick)" }),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn’t switch the workflow. profile is locked",
    );
    expect(screen.getByRole("combobox")).toHaveAttribute("data-value", "deep");
    expect(screen.getByRole("combobox")).toBeEnabled();
    expect(screen.queryByText(/Workflow unavailable/)).not.toBeInTheDocument();
    expect(onProfileChange).not.toHaveBeenCalled();
  });

  it("compares every workflow in one table, restores focus, and switches only on Use workflow", async () => {
    const user = userEvent.setup();
    mockLoad(makeConfig());
    const onProfileChange = vi.fn();
    renderPanel({ onProfileChange });
    await user.click(
      await screen.findByRole("button", { name: "Compare workflows" }),
    );
    expect(
      screen.getByRole("dialog", { name: "Compare workflows" }),
    ).toBeVisible();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Compare workflows" }),
    ).toHaveFocus();

    await user.click(
      await screen.findByRole("button", { name: "Compare workflows" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getAllByRole("radio")).toHaveLength(profiles.length);
    expect(
      dialog.getByRole("columnheader", { name: "Accepts" }),
    ).toBeInTheDocument();
    expect(
      dialog.getByRole("radio", { name: /Paper Review \(Full\)/ }),
    ).toBeChecked();
    expect(dialog.getByText("Current")).toBeInTheDocument();
    const use = dialog.getByRole("button", { name: "Use workflow" });
    expect(use).toBeDisabled();

    await user.click(
      dialog.getByRole("radio", { name: /Paper Review \(Quick\)/ }),
    );
    // The radios carry the choice; rows of a plain table are not selectable.
    const chosenRow = dialog
      .getByRole("radio", { name: /Paper Review \(Quick\)/ })
      .closest("tr")!;
    expect(chosenRow).not.toHaveAttribute("aria-selected");
    expect(chosenRow).toHaveAttribute("data-chosen");
    expect(invoke).not.toHaveBeenCalledWith(
      "switch_profile",
      expect.anything(),
    );
    expect(screen.getByRole("dialog")).toBeVisible();
    await user.click(use);
    await waitFor(() =>
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument(),
    );
    expect(invoke).toHaveBeenCalledWith("switch_profile", { id: "quick" });
    expect(onProfileChange).toHaveBeenCalledOnce();
  });

  it("keeps the comparison open and shows a failed switch inside it", async () => {
    const user = userEvent.setup();
    mockLoad(makeConfig());
    const load = invoke.getMockImplementation()!;
    invoke.mockImplementation((cmd: string, args?: unknown) =>
      cmd === "switch_profile"
        ? Promise.reject(new Error("profile is locked"))
        : load(cmd, args),
    );
    renderPanel();
    await user.click(
      await screen.findByRole("button", { name: "Compare workflows" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    await user.click(dialog.getByRole("radio", { name: /Slide Review/ }));
    await user.click(dialog.getByRole("button", { name: "Use workflow" }));
    expect(
      await dialog.findByText(
        /Couldn’t switch the workflow. profile is locked/,
      ),
    ).toBeVisible();
    // Announced once, from the dialog, not again from the picker behind it.
    expect(screen.getAllByRole("alert")).toHaveLength(1);
    expect(dialog.getByRole("alert")).toHaveTextContent("profile is locked");
    await user.click(dialog.getByRole("button", { name: "Cancel" }));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(
      screen.queryByText(/Couldn’t switch the workflow/),
    ).not.toBeInTheDocument();
  });

  it("marks a workflow that needs repair and does not let it be chosen", async () => {
    const user = userEvent.setup();
    mockLoad(makeConfig());
    const load = invoke.getMockImplementation()!;
    invoke.mockImplementation((cmd: string, args?: unknown) =>
      cmd === "list_profiles"
        ? Promise.resolve([
            ...profiles,
            {
              id: "broken",
              name: "Old template",
              step_count: 1,
              builtin: false,
              invalid: "A step has no model.",
            },
          ])
        : load(cmd, args),
    );
    renderPanel();
    await user.click(
      await screen.findByRole("button", { name: "Compare workflows" }),
    );
    const dialog = within(screen.getByRole("dialog"));
    expect(dialog.getByRole("radio", { name: /Old template/ })).toBeDisabled();
    expect(
      dialog.getByText("Needs repair: A step has no model."),
    ).toBeVisible();
  });

  it("groups built-in workflows apart and offers to customize one", async () => {
    mockLoad(makeConfig(), "auto-paper-review");
    renderPanel();
    const user = userEvent.setup();
    await user.click(await screen.findByRole("combobox"));
    expect(
      screen
        .getAllByRole("group")
        .map((group) => group.getAttribute("aria-label")),
    ).toEqual(["Built-in", "Your workflows"]);
    await user.keyboard("{Escape}");
    await user.click(screen.getByRole("button", { name: "Workflow actions" }));
    expect(
      screen.getByRole("menuitem", { name: /Duplicate to edit…/ }),
    ).toHaveTextContent("Built-in workflows stay as shipped.");
  });

  it("calls onConfigure when Edit workflow is clicked", async () => {
    mockLoad(makeConfig());
    const onConfigure = vi.fn();
    renderPanel({ onConfigure });

    await chooseDesignAction(userEvent.setup(), "Edit workflow");
    expect(onConfigure).toHaveBeenCalledTimes(1);
  });

  it.each(["auto-paper-review", "deep"])(
    "shows no specialist role count for %s",
    async (profile) => {
      const config = makeConfig();
      config.orientation_schema = { "x-pipeline-contract": "auto-review-v2" };
      mockLoad(config, profile);
      renderPanel();
      await screen.findByRole("combobox");
      expect(
        screen.queryByText(/This workflow selects.*specialist roles/),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByRole("button", { name: "Browse specialist catalog" }),
      ).not.toBeInTheDocument();
      await userEvent
        .setup()
        .click(screen.getByRole("button", { name: "Workflow actions" }));
      expect(
        screen.getByRole("menuitem", {
          name: /edit workflow|duplicate to edit/i,
        }),
      ).toBeEnabled();
    },
  );
});
