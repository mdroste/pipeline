import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, expect, it, vi } from "vitest";
import ComparisonModelControl from "./ComparisonModelControl";
import { makeSettings } from "../test/settingsFixtures";
const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
beforeEach(() => invoke.mockReset());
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
  await user.click(screen.getByText(/Compare with/));
  await user.click(screen.getByRole("combobox", { name: "Default model" }));
  await user.click(screen.getByRole("option", { name: "two" }));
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
  await user.click(screen.getByText(/Compare with/));
  await user.click(screen.getByRole("combobox", { name: "Default model" }));
  await user.click(screen.getByRole("option", { name: "two" }));
  expect(onChange).toHaveBeenLastCalledWith(null);
  await user.click(screen.getByRole("button", { name: "Retry connection" }));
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
    expect.objectContaining({
      refresh: true,
      settings: expect.objectContaining({ default_model: "two" }),
    }),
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
});
