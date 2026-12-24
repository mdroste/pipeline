import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import type { HubListing, HubPage } from "../../lib/localModels";
import { localOverview } from "../../test/localModelsFixture";
import GetModelDialog from "./GetModelDialog";

const invoke = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
vi.mock("@tauri-apps/plugin-shell", () => ({ open: vi.fn() }));

const listing = (id: string, patch: Partial<HubListing> = {}): HubListing => ({
  id,
  license: "apache-2.0",
  gated: false,
  tools: true,
  longest: 262_144,
  parameters: 27e9,
  downloads: 5,
  updated: "2026-12-08",
  ...patch,
});
const page = (patch: Partial<HubPage> = {}): HubPage => ({
  listing: listing("google/gemma-4"),
  versions: [
    { label: "Q4_K_M", bytes: 5e9, images: true, quality: "good" },
    { label: "Q8_0", bytes: 60e9, images: true, quality: "high" },
  ],
  copies: [],
  suggested: 0,
  ...patch,
});

function show(found: HubPage, token = false) {
  invoke.mockImplementation((command: string) => {
    if (command === "local_hub_search")
      return Promise.resolve([listing("google/gemma-4")]);
    if (command === "local_hub_page") return Promise.resolve(found);
    return Promise.resolve();
  });
  const onDownload = vi.fn();
  render(
    <GetModelDialog
      engine={localOverview().engine}
      token={token}
      onClose={vi.fn()}
      onDownload={onDownload}
    />,
  );
  return onDownload;
}

describe("GetModelDialog", () => {
  beforeEach(() => invoke.mockReset());

  it("goes from a search to a version that fits", async () => {
    const onDownload = show(page());
    await userEvent.type(screen.getByRole("searchbox"), "gemma{Enter}");
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith("local_hub_search", {
        words: "gemma",
        everything: false,
      }),
    );
    await userEvent.click(
      await screen.findByRole("button", { name: /google\/gemma-4/ }),
    );
    const table = await screen.findByRole("table");
    expect(table).toHaveTextContent("Q4_K_M (suggested)");
    expect(table).toHaveTextContent("Too large for this computer");
    await userEvent.click(
      screen.getByRole("button", { name: "Download Q4_K_M" }),
    );
    expect(invoke).toHaveBeenCalledWith("local_model_download", {
      model: "google/gemma-4",
      label: "Q4_K_M",
    });
    await waitFor(() => expect(onDownload).toHaveBeenCalled());
  });

  it("opens a pasted link and offers copies the engine can run", async () => {
    const copies = [listing("unsloth/Muse-GGUF")];
    show(page({ versions: [], copies, suggested: null }));
    await userEvent.type(
      screen.getByRole("searchbox"),
      "https://huggingface.co/meta/Muse{Enter}",
    );
    expect(invoke).toHaveBeenCalledWith("local_hub_page", {
      model: "https://huggingface.co/meta/Muse",
    });
    expect(
      await screen.findByRole("button", { name: /unsloth\/Muse-GGUF/ }),
    ).toBeVisible();
  });

  it("asks for a token before a model with terms to accept", async () => {
    show(page({ listing: listing("meta/Muse", { gated: true }) }));
    await userEvent.type(screen.getByRole("searchbox"), "meta/Muse{Enter}");
    const download = await screen.findByRole("button", {
      name: "Download Q4_K_M",
    });
    expect(download).toBeDisabled();
    await userEvent.type(screen.getByLabelText("Read token"), "hf_abc");
    await userEvent.click(screen.getByRole("button", { name: "Save token" }));
    expect(invoke).toHaveBeenCalledWith("local_hub_token", {
      token: "hf_abc",
    });
    await waitFor(() => expect(download).toBeEnabled());
  });
});
