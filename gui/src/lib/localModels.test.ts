import { describe, expect, it, vi } from "vitest";
import {
  localModelLabel,
  modelAbilities,
  modelReads,
  modelSize,
  sameLocalModel,
  type LocalModel,
} from "./localModels";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const model = (facts: Partial<LocalModel>): LocalModel => ({
  id: "m",
  name: "m",
  parameters: null,
  bytes: null,
  tools: null,
  images: null,
  window: null,
  longest: null,
  elsewhere: null,
  ...facts,
});

describe("local model names", () => {
  it("names the app a model belongs to", () => {
    expect(localModelLabel("ollama::qwen3.6:latest")).toBe(
      "qwen3.6:latest (Ollama)",
    );
    expect(localModelLabel("lmstudio::google/gemma-4")).toBe(
      "google/gemma-4 (LM Studio)",
    );
    for (const plain of ["qwen3.6", "ollama/qwen", "other::m", "ollama::", ""])
      expect(localModelLabel(plain)).toBe(plain);
  });

  it("finds an Ollama model saved without its tag", () => {
    expect(sameLocalModel("qwen3.6:latest", "qwen3.6")).toBe(true);
    expect(sameLocalModel("ollama::qwen3.6:latest", "ollama::qwen3.6")).toBe(
      true,
    );
    expect(sameLocalModel("qwen3.6:latest", "ollama::qwen3.6")).toBe(false);
    // A model that can't be chosen yet never looks chosen.
    expect(sameLocalModel("", "")).toBe(false);
  });
});

describe("what a model can do", () => {
  it("says only what is known", () => {
    expect(modelAbilities(model({ tools: true, images: true }))).toBe(
      "Tools, Images",
    );
    expect(modelAbilities(model({ tools: false, images: true }))).toBe(
      "No tools",
    );
    expect(modelAbilities(model({}))).toBe("");
  });

  it("gives the size in use before the largest one", () => {
    expect(modelReads(model({ longest: 262_144 }))).toBe("Up to 256K tokens");
    expect(modelReads(model({ longest: 1_048_576 }))).toBe("Up to 1M tokens");
    expect(modelReads(model({ window: 32_768, longest: 262_144 }))).toBe(
      "32K tokens",
    );
    expect(modelReads(model({}))).toBe("");
  });

  it("says when the text would leave this computer", () => {
    expect(modelSize(model({ bytes: 23_938_333_577 }))).toBe("23.9 GB");
    expect(modelSize(model({ elsewhere: "https://ollama.com:443" }))).toBe(
      "Runs on ollama.com",
    );
  });
});
