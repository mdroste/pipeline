import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import ComparisonModelControl from "./ComparisonModelControl";
import { makeSettings } from "../test/settingsFixtures";
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
// Vitest would call a returned mock after each test.
beforeEach(() => {
  invoke.mockReset();
});

/** Picks one of the Claude models. */
async function chooseModel(
  user: ReturnType<typeof userEvent.setup>,
  model: string,
) {
  await user.click(screen.getByRole("button", { name: /^Compare with: / }));
  const claude = within(screen.getByRole("group", { name: "Claude" }));
  await user.click(claude.getByRole("option", { name: model }));
}
it("captures a comparison-only model override without saving global settings", async () => {
  invoke.mockImplementation(async (command) =>
    command === "get_settings"
      ? {
          settings: {
            ...makeSettings(),
            preferred_provider: "claude",
            default_model: "one",
            default_model_chosen: true,
          },
        }
      : {
          provider: "claude",
          default_model: "one",
          models: ["one", "two"].map((id) => ({
            id,
            display_name: id,
            description: "",
            supported_efforts: [],
          })),
          roles: [],
        },
  );
  const onChange = vi.fn();
  const user = userEvent.setup();
  render(<ComparisonModelControl onChange={onChange} />);
  await waitFor(() =>
    expect(onChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ model: "one", accessMode: "subscription" }),
    ),
  );
  await chooseModel(user, "two");
  await waitFor(() =>
    expect(onChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ provider: "claude", model: "two" }),
    ),
  );
  expect(
    invoke.mock.calls.filter(([command]) => command === "get_settings"),
  ).toHaveLength(1);
  expect(
    invoke.mock.calls.some(([command]) => command === "save_settings"),
  ).toBe(false);
  expect(screen.getByText("Claude plan")).toBeVisible();
  expect(screen.getByText(/Sends both reports/)).toBeVisible();
  // Only an API connection is billed.
  expect(screen.queryByText(/billed by the provider/)).toBeNull();
});

it("blocks a cached connection failure and retries without losing the local model choice", async () => {
  const settings = {
    ...makeSettings(),
    preferred_provider: "claude",
    default_model: "one",
    default_model_chosen: true,
  };
  const catalog = {
    provider: "claude",
    default_model: "one",
    models: ["one", "two"].map((id) => ({
      id,
      display_name: id,
      description: "",
      supported_efforts: [],
    })),
    roles: [],
  };
  invoke.mockImplementation(async (command, args) => {
    if (command === "get_settings") return { settings };
    if (command === "get_model_catalog")
      return args.refresh
        ? catalog
        : { ...catalog, stale: true, warning: "Sign in to reconnect." };
  });
  const onChange = vi.fn();
  const user = userEvent.setup();
  render(<ComparisonModelControl onChange={onChange} />);
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Sign in to reconnect.",
  );
  expect(onChange).toHaveBeenLastCalledWith(null);
  await chooseModel(user, "two");
  expect(onChange).toHaveBeenLastCalledWith(null);
  await user.click(screen.getByRole("button", { name: "Retry" }));
  await waitFor(() =>
    expect(onChange).toHaveBeenLastCalledWith(
      expect.objectContaining({ model: "two" }),
    ),
  );
  expect(
    invoke.mock.calls.filter(([command]) => command === "get_settings"),
  ).toHaveLength(1);
  expect(invoke).toHaveBeenLastCalledWith(
    "get_model_catalog",
    expect.objectContaining({ provider: "claude", refresh: true }),
  );
});
it("explains a missing API connection even when model names are cached", async () => {
  invoke.mockImplementation(async (command) =>
    command === "get_settings"
      ? {
          settings: {
            ...makeSettings(),
            preferred_provider: "claude",
            claude_access_mode: "api",
            anthropic_api_key: "",
            default_model: "one",
          },
        }
      : {
          provider: "claude",
          models: [{ id: "one", display_name: "One", supported_efforts: [] }],
          roles: [],
        },
  );
  const onChange = vi.fn();
  render(<ComparisonModelControl onChange={onChange} />);
  expect(
    await screen.findByText("Connect this model in Settings to compare."),
  ).toBeVisible();
  expect(onChange).toHaveBeenLastCalledWith(null);
  expect(screen.getByText(/API use is billed by the provider\./)).toBeVisible();
});

it("switches one comparison between a plan and an API key", async () => {
  const settings = {
    ...makeSettings(),
    preferred_provider: "claude",
    claude_access_mode: "subscription",
    anthropic_api_key: "saved",
    default_model: "plan-model",
    default_model_chosen: true,
  };
  invoke.mockImplementation(async (command, args) => {
    if (command === "get_settings") return { settings };
    const id =
      args.settings.claude_access_mode === "api" ? "api-model" : "plan-model";
    return {
      provider: args.provider,
      default_model: id,
      models: [{ id, display_name: id, supported_efforts: [] }],
      roles: [],
    };
  });
  const onChange = vi.fn();
  const user = userEvent.setup();
  render(<ComparisonModelControl onChange={onChange} />);
  await waitFor(() =>
    expect(onChange).toHaveBeenLastCalledWith(
      expect.objectContaining({
        model: "plan-model",
        accessMode: "subscription",
      }),
    ),
  );
  await user.click(screen.getByRole("combobox", { name: "Connection" }));
  await user.click(screen.getByRole("option", { name: "Anthropic API key" }));
  await waitFor(() =>
    expect(onChange).toHaveBeenLastCalledWith({
      provider: "claude",
      model: "api-model",
      effort: "",
      accessMode: "api",
    }),
  );
  expect(screen.getByText(/API use is billed by the provider\./)).toBeVisible();
  expect(
    invoke.mock.calls.some(([command]) => command === "save_settings"),
  ).toBe(false);
});
