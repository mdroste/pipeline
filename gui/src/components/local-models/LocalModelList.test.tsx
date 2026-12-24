import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { LocalModel, LocalSource } from "../../lib/localModels";
import LocalModelList from "./LocalModelList";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));

const model = (id: string, name: string, facts: Partial<LocalModel> = {}) => ({
  id,
  name,
  parameters: null,
  bytes: 23_938_333_577,
  tools: true,
  images: true,
  window: null,
  longest: 262_144,
  elsewhere: null,
  ...facts,
});
const qwen = model("qwen3.6:latest", "qwen3.6:latest");
const ollama: LocalSource = {
  id: "ollama",
  name: "Ollama",
  state: "running",
  canStart: false,
  models: [qwen],
};
const studio: LocalSource = {
  id: "lmstudio",
  name: "LM Studio",
  state: "stopped",
  canStart: true,
  models: [model("", "Muse-Glimmer-1.5-30B", { bytes: 15_686_273_760 })],
};

function show(value = "") {
  const props = {
    onChange: vi.fn(),
    onSources: vi.fn(),
    onRefresh: vi.fn(),
  };
  render(
    <LocalModelList
      serverUrl="http://localhost:11434/v1"
      value={value}
      {...props}
    />,
  );
  return props;
}

describe("LocalModelList", () => {
  beforeEach(() => invoke.mockReset());

  it("lists each app’s models and saves the chosen one", async () => {
    invoke.mockResolvedValue([ollama, studio]);
    const { onChange, onSources } = show();
    const choice = await screen.findByRole("radio", { name: "qwen3.6:latest" });
    expect(invoke).toHaveBeenCalledWith("local_models_list", {
      serverUrl: "http://localhost:11434/v1",
    });
    const row = choice.closest("tr")!;
    expect(row).toHaveTextContent("Tools, Images");
    expect(row).toHaveTextContent("Up to 256K tokens");
    expect(row).toHaveTextContent("23.9 GB");
    expect(onSources).toHaveBeenCalledWith([ollama, studio]);
    await userEvent.click(choice);
    expect(onChange).toHaveBeenCalledWith("qwen3.6:latest");
  });

  it("marks a model saved without its tag", async () => {
    invoke.mockResolvedValue([ollama]);
    show("qwen3.6");
    expect(
      await screen.findByRole("radio", { name: "qwen3.6:latest" }),
    ).toBeChecked();
  });

  it("starts a closed app only when asked, then lists its models", async () => {
    let running = false;
    invoke.mockImplementation((command: string) => {
      if (command === "local_models_start") {
        running = true;
        return Promise.resolve();
      }
      const muse = model("lmstudio::meta/muse", "Muse Glimmer 1.5");
      return Promise.resolve([
        running
          ? { ...studio, state: "running", canStart: false, models: [muse] }
          : studio,
      ]);
    });
    const { onRefresh } = show();
    const group = await screen.findByRole("rowgroup", { name: "LM Studio" });
    expect(group).toHaveTextContent("Not running");
    expect(within(group).getByRole("radio")).toBeDisabled();
    expect(invoke).not.toHaveBeenCalledWith(
      "local_models_start",
      expect.anything(),
    );
    await userEvent.click(
      within(group).getByRole("button", { name: "Start LM Studio" }),
    );
    expect(invoke).toHaveBeenCalledWith("local_models_start", {
      app: "lmstudio",
    });
    expect(
      await screen.findByRole("radio", { name: "Muse Glimmer 1.5" }),
    ).toBeEnabled();
    await waitFor(() => expect(onRefresh).toHaveBeenCalled());
  });

  it("explains a start that failed and keeps the list", async () => {
    invoke.mockImplementation((command: string) =>
      command === "local_models_start"
        ? Promise.reject("Ollama didn’t start. Open it yourself.")
        : Promise.resolve([{ ...ollama, state: "stopped", canStart: true }]),
    );
    show();
    await userEvent.click(
      await screen.findByRole("button", { name: "Start Ollama" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Ollama didn’t start.",
    );
    expect(screen.getByRole("radio")).toBeInTheDocument();
  });

  it("names a chosen model that isn’t in the list now", async () => {
    invoke.mockResolvedValue([studio]);
    show("lmstudio::meta/muse-glimmer");
    expect(
      await screen.findByText("Selected: meta/muse-glimmer (LM Studio)"),
    ).toBeVisible();
  });
});
