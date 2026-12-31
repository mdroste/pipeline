import { describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import ModelOverrides from "./ModelOverrides";
import { makeSettings } from "../../test/settingsFixtures";
import { chooseOption, selectOptionLabels } from "../../test/selectHelpers";
import type { StepConfig } from "../../lib/workflowTypes";
import type { ModelCatalog } from "../../lib/reviewModelTypes";

function step(phase: StepConfig["phase"]): StepConfig {
  return {
    id: "technical",
    label: "Technical",
    prompt: "",
    enabled: true,
    phase,
    tools: [],
    agents: [],
    context: { include: [] },
  };
}

describe("ModelOverrides", () => {
  it("shows the thinking default for the effective inherited or pinned model", async () => {
    const user = userEvent.setup();
    const settings = {
      ...makeSettings(),
      preferred_provider: "codex",
      default_sequential_agent: "codex",
      default_sequential_model_overrides: {
        "codex:cli": { mode: "pinned" as const, model: "model-b" },
      },
    };
    const catalog = {
      provider: "codex",
      transport: "cli",
      default_model: "model-a",
      roles: [],
      models: [
        {
          id: "model-a",
          display_name: "A",
          default_effort: "medium",
          supported_efforts: ["medium"],
        },
        {
          id: "model-b",
          display_name: "B",
          default_effort: "high",
          supported_efforts: ["high"],
        },
      ],
    } as unknown as ModelCatalog;
    const props = { settings, catalogs: { codex: catalog }, onChange: vi.fn() };
    const { rerender } = render(
      <ModelOverrides {...props} step={step("sequential")} />,
    );
    await user.click(screen.getByText("Model overrides"));
    const thinking = screen.getByLabelText("codex cli thinking");
    expect(thinking).toHaveTextContent("High (default)");
    await user.click(thinking);
    expect(
      within(screen.getByRole("listbox")).getByRole("option", {
        name: /High \(default\)/,
      }),
    ).toHaveTextContent("ChatGPT default thinking: High");
    await user.keyboard("{Escape}");
    rerender(
      <ModelOverrides
        {...props}
        step={{ ...step("sequential"), model: "model-a" }}
      />,
    );
    expect(thinking).toHaveTextContent("Medium (default)");
    rerender(
      <ModelOverrides
        {...props}
        step={{
          ...step("sequential"),
          model_overrides: {
            "codex:cli": { mode: "pinned", model: "model-a" },
          },
        }}
      />,
    );
    expect(thinking).toHaveTextContent("Medium (default)");
    rerender(
      <ModelOverrides
        {...props}
        step={{ ...step("sequential"), agents: ["codex"] }}
      />,
    );
    expect(thinking).toHaveTextContent("Medium (default)");
    rerender(
      <ModelOverrides
        {...props}
        step={{ ...step("sequential"), effort: "low" }}
      />,
    );
    expect(thinking).toHaveTextContent("Low (step)");
    // One for the provider as a whole comes before it, as in a run.
    rerender(
      <ModelOverrides
        {...props}
        step={{
          ...step("sequential"),
          effort: "low",
          effort_overrides: { codex: "high" },
        }}
      />,
    );
    expect(thinking).toHaveTextContent("High (step)");
    rerender(
      <ModelOverrides
        {...props}
        settings={{
          ...settings,
          default_sequential_effort_overrides: { "codex:cli": "low" },
        }}
        step={{ ...step("sequential"), effort_overrides: { codex: "high" } }}
      />,
    );
    expect(thinking).toHaveTextContent("High (step)");
  });

  it("lists the phase default agents for a step without its own agents", async () => {
    const user = userEvent.setup();
    const settings = {
      ...makeSettings(),
      preferred_provider: "claude",
      default_parallel_agents: ["codex", "antigravity"],
      default_sequential_agent: "codex",
    };
    const onChange = vi.fn();
    const { rerender } = render(
      <ModelOverrides
        step={step("parallel")}
        settings={settings}
        catalogs={{}}
        onChange={onChange}
      />,
    );
    await user.click(screen.getByText("Model overrides"));
    expect(
      screen.getByRole("combobox", { name: "codex cli model override" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("combobox", { name: "antigravity api model override" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("combobox", { name: /^claude/ }),
    ).not.toBeInTheDocument();

    rerender(
      <ModelOverrides
        step={step("sequential")}
        settings={{ ...settings, default_sequential_agent: "claude" }}
        catalogs={{}}
        onChange={onChange}
      />,
    );
    expect(
      screen.getByRole("combobox", { name: "claude cli model override" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("combobox", { name: /^codex/ }),
    ).not.toBeInTheDocument();
  });

  it("groups roles and exact models and saves the chosen one", async () => {
    const user = userEvent.setup();
    const settings = {
      ...makeSettings(),
      preferred_provider: "codex",
      default_sequential_agent: "codex",
    };
    const catalog = {
      provider: "codex",
      transport: "cli",
      default_model: "model-a",
      roles: [{ id: "fast", label: "Fast", model: "model-a" }],
      models: [{ id: "model-b", display_name: "B" }],
    } as unknown as ModelCatalog;
    const onChange = vi.fn();
    render(
      <ModelOverrides
        step={step("sequential")}
        settings={settings}
        catalogs={{ codex: catalog }}
        onChange={onChange}
      />,
    );
    await user.click(screen.getByText("Model overrides"));
    const model = screen.getByRole("combobox", {
      name: "codex cli model override",
    });
    const labels = await selectOptionLabels(user, model);
    expect(labels.slice(1)).toEqual(["Fast (model-a)", "B"]);
    await user.click(model);
    expect(
      screen.getByRole("group", { name: "Stable roles" }),
    ).toHaveTextContent("Fast (model-a)");
    expect(
      screen.getByRole("group", { name: "Pin exact model" }),
    ).toHaveTextContent("B");
    await user.keyboard("{Escape}");
    await chooseOption(user, model, "B");
    expect(onChange).toHaveBeenLastCalledWith({
      model: "",
      model_overrides: { "codex:cli": { mode: "pinned", model: "model-b" } },
    });
  });
});
