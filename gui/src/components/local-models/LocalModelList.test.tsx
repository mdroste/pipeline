import {
  cleanup,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { LocalModel, LocalSource } from "../../lib/localModels";
import { localOverview } from "../../test/localModelsFixture";
import LocalModelList from "./LocalModelList";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));
const confirmDialog = vi.hoisted(() => vi.fn());
vi.mock("../DialogService", () => ({ confirmDialog, notify: vi.fn() }));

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
    invoke.mockResolvedValue(localOverview({ sources: [ollama, studio] }));
    const { onChange, onSources } = show();
    const choice = await screen.findByRole("radio", { name: "qwen3.6:latest" });
    expect(invoke).toHaveBeenCalledWith("local_models_overview", {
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
    invoke.mockResolvedValue(localOverview({ sources: [ollama] }));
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
      const open: LocalSource = {
        ...studio,
        state: "running",
        canStart: false,
        models: [muse],
      };
      return Promise.resolve(
        localOverview({ sources: [running ? open : studio] }),
      );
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
        : Promise.resolve(
            localOverview({
              sources: [{ ...ollama, state: "stopped", canStart: true }],
            }),
          ),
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
    invoke.mockResolvedValue(localOverview({ sources: [studio] }));
    show("lmstudio::meta/muse-glimmer");
    expect(
      await screen.findByText("Selected: meta/muse-glimmer (LM Studio)"),
    ).toBeVisible();
  });

  const engine = { ...localOverview().engine, installed: true };
  const own: LocalSource = {
    id: "pipeline",
    name: "Pipeline",
    state: "running",
    canStart: false,
    models: [
      model("pipeline::Qwen/Toy-GGUF/Toy-Q4_K_M", "Toy", { room: "enough" }),
      model("pipeline::big/Big-GGUF/Big-Q8_0", "Big", { room: "tooLarge" }),
    ],
  };
  const toy = {
    job: "old",
    revision: "a",
    model: "Qwen/Toy-GGUF",
    label: "Q4_K_M",
    pieces: [{ name: "Toy-Q4_K_M.gguf" }],
    state: "done" as const,
    update: false,
    bytes: 4e8,
    received: 4e8,
  };

  it("sets up Pipeline’s engine only when asked", async () => {
    invoke.mockResolvedValue(localOverview());
    show();
    const button = await screen.findByRole("button", {
      name: "Set up (17.9 MB)",
    });
    expect(invoke).not.toHaveBeenCalledWith("local_engine_install");
    await userEvent.click(button);
    expect(invoke).toHaveBeenCalledWith("local_engine_install");
  });

  it("won’t choose a model that is too large, and removes only its own", async () => {
    invoke.mockResolvedValue(
      localOverview({ engine, sources: [own], downloads: [toy] }),
    );
    confirmDialog.mockResolvedValue(true);
    show();
    const big = await screen.findByRole("radio", { name: /^Big/ });
    expect(big).toBeDisabled();
    expect(big.closest("tr")).toHaveTextContent("Too large for this computer");
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Big" }),
    );
    expect(screen.getByRole("menuitem", { name: /Check/ })).toBeVisible();
    expect(screen.queryByRole("menuitem", { name: "Remove…" })).toBeNull();
    await userEvent.keyboard("{Escape}");
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for Toy" }),
    );
    await userEvent.click(screen.getByRole("menuitem", { name: "Remove…" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("local_model_remove", {
        job: "old",
        installed: true,
      }),
    );
  });

  it("acts on the version of the row, not on one with a shorter label", async () => {
    const version = (job: string, label: string, update: boolean) => ({
      ...toy,
      job,
      model: "pub/X-GGUF",
      label,
      update,
      pieces: [{ name: `${label}/X-${label}.gguf` }, { name: "mmproj.gguf" }],
    });
    const models = ["Q6_K", "UD-Q6_K_XL", "Q8_0"].map((label) =>
      model(`pipeline::pub/X-GGUF/X-${label}`, `X-${label}`),
    );
    invoke.mockResolvedValue(
      localOverview({
        engine,
        sources: [{ ...own, models }],
        downloads: [
          version("short", "Q6_K", true),
          version("long", "UD-Q6_K_XL", false),
        ],
      }),
    );
    confirmDialog.mockReset().mockResolvedValue(true);
    show();
    await userEvent.click(
      await screen.findByRole("button", { name: "Actions for X-UD-Q6_K_XL" }),
    );
    // The update is the other version's.
    expect(screen.queryByRole("menuitem", { name: "Update" })).toBeNull();
    await userEvent.click(screen.getByRole("menuitem", { name: "Remove…" }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("local_model_remove", {
        job: "long",
        installed: true,
      }),
    );
    expect(confirmDialog).toHaveBeenCalledWith(
      expect.any(String),
      expect.objectContaining({ title: "Remove “pub/X-GGUF UD-Q6_K_XL”?" }),
    );
    // Another program downloaded this one.
    await userEvent.click(
      screen.getByRole("button", { name: "Actions for X-Q8_0" }),
    );
    expect(screen.queryByRole("menuitem", { name: "Remove…" })).toBeNull();
  });

  it("offers the engine only where it can be set up", async () => {
    const folder: LocalSource = {
      id: "huggingface",
      name: "Hugging Face folder",
      state: "folder",
      canStart: false,
      models: [model("", "Toy")],
    };
    invoke.mockResolvedValue(localOverview({ sources: [folder] }));
    show();
    expect(
      await screen.findByText(/set up Pipeline to run models, or import it/),
    ).toBeVisible();
    cleanup();
    invoke.mockResolvedValue(
      localOverview({
        sources: [folder],
        engine: { ...localOverview().engine, supported: false },
      }),
    );
    show();
    expect(
      await screen.findByText("To use one, import it into LM Studio"),
    ).toBeVisible();
    expect(screen.queryByRole("button", { name: /^Set up/ })).toBeNull();
  });

  it("explains a restart before a model was unloaded, and waits to be told", async () => {
    invoke.mockResolvedValue(
      localOverview({ engine: { ...engine, interrupted: "Muse 30B" } }),
    );
    show();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("Pipeline didn’t unload Muse 30B properly");
    // Pipeline may have crashed before an ordinary restart.
    expect(alert).not.toHaveTextContent("unexpectedly");
    await userEvent.click(
      screen.getByRole("button", { name: "Allow local models" }),
    );
    expect(invoke).toHaveBeenCalledWith("local_engine_allow_again");
  });

  it("shows a paused download and continues it", async () => {
    const paused = { ...toy, state: "paused" as const, received: 1e8 };
    invoke.mockResolvedValue(localOverview({ engine, downloads: [paused] }));
    show();
    const list = await screen.findByRole("list", { name: "Downloads" });
    expect(list).toHaveTextContent("100 MB of 400 MB · Paused");
    expect(within(list).getByRole("progressbar")).toHaveAttribute(
      "aria-valuenow",
      "25",
    );
    await userEvent.click(within(list).getByRole("button", { name: "Resume" }));
    expect(invoke).toHaveBeenCalledWith("local_model_resume", {
      job: "old",
    });
  });

  it("targets only the pending job when an installed revision has the same label", async () => {
    const waiting = {
      ...toy,
      job: "next",
      revision: "b",
      state: "waiting" as const,
      received: 0,
    };
    invoke.mockResolvedValue(
      localOverview({ engine, downloads: [toy, waiting] }),
    );
    show();
    await userEvent.click(await screen.findByRole("button", { name: "Stop" }));
    expect(invoke).toHaveBeenCalledWith("local_model_remove", {
      job: "next",
      installed: false,
    });
  });
  it("looks through the apps again when its card checks the connection", async () => {
    invoke.mockResolvedValue(localOverview({ sources: [] }));
    const list = (checks: number) => (
      <LocalModelList
        serverUrl="http://localhost:11434/v1"
        checks={checks}
        value=""
        onChange={vi.fn()}
        onRefresh={vi.fn()}
      />
    );
    const { rerender } = render(list(0));
    await screen.findByText(/appear here/);
    invoke.mockResolvedValue(localOverview({ sources: [studio] }));
    rerender(list(1));
    expect(
      await screen.findByRole("rowgroup", { name: "LM Studio" }),
    ).toBeVisible();
  });
  it("refreshes models when a revision changes at a constant installed count", async () => {
    const next = { ...toy, job: "next", revision: "b" };
    invoke
      .mockResolvedValueOnce(
        localOverview({
          engine,
          downloads: [toy, { ...next, state: "downloading" }],
        }),
      )
      .mockResolvedValueOnce([engine, [next]])
      .mockResolvedValue(
        localOverview({ engine, downloads: [next], sources: [own] }),
      );
    const { onRefresh } = show();
    await screen.findByRole("radio", { name: /^Toy/ }, { timeout: 3000 });
    expect(onRefresh).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledTimes(3);
  });
});
