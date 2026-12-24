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
  /** For Pipeline's own engine: whose folder the file is in, and its room. */
  from?: string | null;
  room?: "enough" | "notNow" | "tooLarge" | null;
  checked?: LocalModelCheck | null;
}

/** How a model did when Pipeline tried it. */
export interface LocalModelCheck {
  finds: boolean;
  usesTools: boolean;
  keepsFormat: boolean;
  window: number | null;
}

export interface LocalSource {
  id: "pipeline" | "ollama" | "lmstudio" | "huggingface";
  name: string;
  state: "running" | "stopped" | "needsKey" | "notInstalled" | "folder";
  canStart: boolean;
  models: LocalModel[];
}

/** Pipeline's own engine, and the memory it could use. */
export interface EngineInfo {
  supported: boolean;
  installed: boolean;
  downloadBytes: number;
  /** Bytes received while it is being set up. */
  received: number | null;
  loaded: string | null;
  /** A model that was loaded when the computer went down. */
  interrupted: string | null;
  room: number;
  most: number;
}

/** A model Pipeline downloaded, or is downloading. */
export interface LocalDownload {
  model: string;
  label: string;
  state: "waiting" | "downloading" | "paused" | "failed" | "done";
  problem?: string | null;
  update: boolean;
  bytes: number;
  received: number;
}

export interface LocalOverview {
  sources: LocalSource[];
  engine: EngineInfo;
  downloads: LocalDownload[];
  token: boolean;
}

export interface HubListing {
  id: string;
  license: string | null;
  gated: boolean;
  tools: boolean;
  longest: number | null;
  parameters: number | null;
  downloads: number;
  updated: string;
}

export interface HubVersion {
  label: string;
  bytes: number;
  images: boolean;
  quality: "low" | "good" | "high" | "full";
}

export interface HubPage {
  listing: HubListing;
  versions: HubVersion[];
  copies: HubListing[];
  suggested: number | null;
}

export const localModelsClient = {
  overview: (serverUrl: string) =>
    invoke<LocalOverview>("local_models_overview", { serverUrl }),
  progress: () =>
    invoke<[EngineInfo, LocalDownload[]]>("local_models_progress"),
  start: (app: string) => invoke<void>("local_models_start", { app }),
  installEngine: () => invoke<void>("local_engine_install"),
  removeEngine: () => invoke<void>("local_engine_remove"),
  unload: () => invoke<void>("local_engine_unload"),
  allowAgain: () => invoke<void>("local_engine_allow_again"),
  search: (words: string, everything: boolean) =>
    invoke<HubListing[]>("local_hub_search", { words, everything }),
  page: (model: string) => invoke<HubPage>("local_hub_page", { model }),
  saveToken: (token: string) => invoke<void>("local_hub_token", { token }),
  download: (model: string, label: string) =>
    invoke<void>("local_model_download", { model, label }),
  pause: (model: string, label: string) =>
    invoke<void>("local_model_pause", { model, label }),
  resume: (model: string, label: string) =>
    invoke<void>("local_model_resume", { model, label }),
  remove: (model: string, label: string) =>
    invoke<void>("local_model_remove", { model, label }),
  updates: () => invoke<void>("local_model_updates"),
  check: (model: string) =>
    invoke<LocalModelCheck>("local_model_check", { model }),
};

const APPS: Record<string, string> = {
  ollama: "Ollama",
  lmstudio: "LM Studio",
  pipeline: "Pipeline",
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

export const gigabytes = (bytes: number): string =>
  bytes < 1e8
    ? `${Math.round(bytes / 1e6)} MB`
    : `${(bytes / 1e9).toFixed(1)} GB`;

/** What the check found, in the words of what it means for a review. */
export function checkSummary(check: LocalModelCheck): string {
  const trouble = [
    !check.usesTools && "opening files",
    !check.finds && "finding a fact in a long text",
    !check.keepsFormat && "answering in a set format",
  ].filter(Boolean);
  return trouble.length
    ? `Has trouble with ${trouble.join(" and ")}`
    : "Passed the check";
}

/** Tokens the way the Context size setting writes them: 262144 is "256K". */
export function tokens(count: number): string {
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
