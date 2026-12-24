/**
 * Models already on this computer, and the names they are saved under. A model
 * of an app Pipeline found is saved as `ollama::name` or `lmstudio::name`; a
 * plain name belongs to the server typed into Settings.
 */
import { invoke } from "@tauri-apps/api/core";

export interface LocalModel {
  /** What to save when it is chosen. Empty while nothing can run it. */
  id: string;
  name: string;
  parameters: string | null;
  bytes: number | null;
  tools: boolean | null;
  images: boolean | null;
  /** Tokens it reads at once, now and at most. */
  window: number | null;
  longest: number | null;
  /** Another computer its app sends the text to. */
  elsewhere: string | null;
}

export interface LocalSource {
  id: "ollama" | "lmstudio" | "huggingface";
  name: string;
  state: "running" | "stopped" | "needsKey" | "notInstalled" | "folder";
  canStart: boolean;
  models: LocalModel[];
}

export const localModelsClient = {
  list: (serverUrl: string) =>
    invoke<LocalSource[]>("local_models_list", { serverUrl }),
  start: (app: string) => invoke<void>("local_models_start", { app }),
};

const APPS: Record<string, string> = {
  ollama: "Ollama",
  lmstudio: "LM Studio",
};

/** A saved name as a person would say it: "qwen3.6:latest (Ollama)". */
export function localModelLabel(id: string): string {
  const at = id.indexOf("::");
  const app = APPS[id.slice(0, Math.max(at, 0))];
  const name = id.slice(at + 2);
  return app && name ? `${name} (${app})` : id;
}

/** Whether two saved names are one model. Ollama lists `m` as `m:latest`. */
export function sameLocalModel(listed: string, saved: string): boolean {
  return !!listed && (listed === saved || listed === `${saved}:latest`);
}

/** Tokens the way the Context size setting writes them: 262144 is "256K". */
function tokens(count: number): string {
  const thousands = Math.round(count / 1024);
  return thousands >= 1024
    ? `${Math.round(thousands / 1024)}M`
    : `${thousands}K`;
}

export function modelReads(model: LocalModel): string {
  if (model.window) return `${tokens(model.window)} tokens`;
  return model.longest ? `Up to ${tokens(model.longest)} tokens` : "";
}

export function modelAbilities(model: LocalModel): string {
  if (model.tools === false) return "No tools";
  return [model.tools && "Tools", model.images && "Images"]
    .filter(Boolean)
    .join(", ");
}

export function modelSize(model: LocalModel): string {
  if (model.elsewhere)
    return `Runs on ${model.elsewhere.replace(/^https?:\/\//, "").replace(/(:\d+)?\/?$/, "")}`;
  return model.bytes ? `${(model.bytes / 1e9).toFixed(1)} GB` : "";
}
