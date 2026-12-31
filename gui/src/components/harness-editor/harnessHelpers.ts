import { moduleName } from "./harnessCopy";
// Pure helpers for the Workspace harness editor: module grouping and
// capability bundles, preset summaries, access-inheritance rows, and
// instruction lint. No Tauri access; everything here is unit-testable.

import type {
  EffectiveHarness,
  HarnessCatalog,
  HarnessModule,
  HarnessPreset,
  InstructionSection,
  ModuleAvailability,
} from "../../lib/workbench/harnessTypes";
import {
  ACCESS_LEVELS,
  FILE_CHANGES_ALLOWED,
  FILE_CHANGES_CHOICES,
} from "../../lib/assistantAccess";
import { plural } from "../../lib/format";

/** What a profile's switches choose. Saved profiles and automations still list
 *  inspector modules, which opened views Pipeline no longer has. */
type ModuleKind = Exclude<HarnessModule["kind"], "inspector">;

export const hasSwitch = (module: HarnessModule) => module.kind !== "inspector";

/** The modules a copy of `preset` starts with. */
export const modulesForCopy = (
  catalog: Pick<HarnessCatalog, "copyModules">,
  preset: Pick<HarnessPreset, "id" | "modules">,
): string[] => [...(catalog.copyModules?.[preset.id] ?? preset.modules)];

const MODULE_KIND_ORDER: ModuleKind[] = ["context_provider", "tool", "recipe"];

const MODULE_KIND_LABELS: Record<ModuleKind, string> = {
  context_provider: "Context",
  tool: "Tools",
  recipe: "Guided tasks",
};

export function groupModules(modules: HarnessModule[]): Array<{
  kind: ModuleKind;
  label: string;
  modules: HarnessModule[];
}> {
  return MODULE_KIND_ORDER.map((kind) => ({
    kind,
    label: MODULE_KIND_LABELS[kind],
    modules: modules.filter((module) => module.kind === kind),
  })).filter((group) => group.modules.length > 0);
}

/**
 * Capability bundles cover every module a profile chooses. Automatic modules,
 * such as reading the project's papers, are on in every project conversation.
 */
export interface ModuleBundle {
  id: string;
  label: string;
  modules: string[];
}

const BUNDLE_DEFINITIONS: ModuleBundle[] = [
  {
    id: "minimal",
    label: "Instructions only",
    modules: [],
  },
  {
    id: "read",
    label: "Include the manuscript",
    modules: ["paper_context"],
  },
  {
    id: "ledger",
    label: "Manuscript and findings",
    modules: ["paper_context", "research_ledger", "evidence_inspector"],
  },
  {
    id: "execution",
    label: "Manuscript, findings and analyses",
    modules: [
      "paper_context",
      "research_ledger",
      "evidence_inspector",
      "research_execution",
      "results_inspector",
    ],
  },
];

export function moduleBundles(catalog: HarnessModule[]): ModuleBundle[] {
  const known = new Set(catalog.map((module) => module.id));
  return BUNDLE_DEFINITIONS.map((bundle) => ({
    ...bundle,
    modules: bundle.modules.filter((id) => known.has(id)),
  }));
}

function isAutomatic(id: string, catalog: HarnessModule[]) {
  return catalog.find((module) => module.id === id)?.automatic === true;
}

/** Return `selected` in catalog order. Unknown ids are dropped. */
function orderModules(selected: string[], catalog: HarnessModule[]): string[] {
  const wanted = new Set(selected);
  return catalog
    .filter((module) => wanted.has(module.id))
    .map((module) => module.id);
}

/** Replace the profile's chosen modules with the bundle's. */
export function applyBundle(
  bundle: ModuleBundle,
  catalog: HarnessModule[],
): string[] {
  return orderModules(bundle.modules, catalog);
}

export function activeBundle(
  selected: string[],
  bundles: ModuleBundle[],
  catalog: HarnessModule[],
): string | null {
  const switchable = (ids: string[]) =>
    ids
      .filter((id) => !isAutomatic(id, catalog))
      .filter((id) => {
        const module = catalog.find((item) => item.id === id);
        return !module || hasSwitch(module);
      })
      .sort();
  const capabilities = switchable(selected);
  const match = bundles.find((bundle) => {
    const wanted = switchable(bundle.modules);
    return (
      wanted.length === capabilities.length &&
      wanted.every((id, index) => id === capabilities[index])
    );
  });
  return match?.id ?? null;
}

export function toggleModule(
  selected: string[],
  id: string,
  catalog: HarnessModule[],
): string[] {
  return orderModules(
    selected.includes(id)
      ? selected.filter((item) => item !== id)
      : [...selected, id],
    catalog,
  );
}

function joinList(parts: string[]) {
  if (parts.length <= 1) return parts.join("");
  // A second "and" beside the one in a name would read as two lists.
  if (parts.some((part) => part.includes(" and "))) return parts.join(", ");
  if (parts.length === 2) return `${parts[0]} and ${parts[1]}`;
  return `${parts.slice(0, -1).join(", ")}, and ${parts[parts.length - 1]}`;
}

/** One plain sentence describing what a module set does, in the style of the workflow editor's step summaries. */
export function describeModules(
  selected: string[],
  catalog: HarnessModule[],
  instructions: string,
): string {
  // Automatic modules are on in every project conversation, so a profile
  // does not add them.
  const modules = orderModules(selected, catalog)
    .map((id) => catalog.find((module) => module.id === id)!)
    .filter((module) => !module.automatic && hasSwitch(module));
  if (modules.length === 0) {
    return instructions.trim()
      ? "Uses the profile’s instructions with no added sources or research tools."
      : "No added instructions, sources, or research tools.";
  }
  const context = modules.filter(
    (module) => module.kind === "context_provider",
  );
  const tools = modules.filter((module) => module.kind === "tool");
  const parts: string[] = [];
  if (context.length)
    parts.push(...context.map((module) => moduleName(module).toLowerCase()));
  if (tools.length)
    parts.push(
      ...(tools.length <= 2
        ? tools.map((module) => moduleName(module).toLowerCase())
        : [plural(tools.length, "tool")]),
    );
  const sentence = `Adds ${joinList(parts)}.`;
  return instructions.trim() ? sentence : `${sentence} No preset instructions.`;
}

export function describePreset(
  preset: HarnessPreset,
  catalog: HarnessModule[],
): string {
  return describeModules(
    preset.modules,
    catalog,
    preset.baseInstructions ?? preset.instructions,
  );
}

export function availabilityFor(
  id: string,
  availability: ModuleAvailability[] | undefined,
): ModuleAvailability {
  return (
    availability?.find((item) => item.id === id) ?? {
      id,
      available: true,
      reasons: [],
    }
  );
}

// --- Access inheritance -----------------------------------------------------

export type AccessScope = "builtIn" | "global" | "workspace" | "conversation";
export type AccessKey =
  | "mode"
  | "fileMode"
  | "commandNetwork"
  | "commandDomains"
  | "contextBudgetBytes"
  | "webSearch";

export const ACCESS_SCOPES: Array<{ id: AccessScope; label: string }> = [
  { id: "builtIn", label: "Built-in" },
  { id: "global", label: "All projects" },
  { id: "workspace", label: "Project" },
  { id: "conversation", label: "This conversation" },
];

export interface AccessRow {
  key: AccessKey;
  label: string;
  /** What the choices do, where the label does not say. */
  description?: string;
  builtIn: string | number | boolean;
  kind: "select" | "boolean" | "text";
  options?: Array<{ value: string | number; label: string }>;
  /** When set, no scope may override the value; the text explains why. */
  locked?: string;
}

export const ACCESS_ROWS: AccessRow[] = [
  {
    key: "mode",
    label: FILE_CHANGES_ALLOWED,
    description:
      "Whether assistants can change project files, or only read them.",
    builtIn: "inspect",
    kind: "select",
    options: FILE_CHANGES_CHOICES,
  },
  {
    key: "fileMode",
    label: "File changes",
    description:
      "Review copy holds changes in a separate copy until you accept them, and Direct edits writes them to your files. With Direct edits, commands the assistant writes can only read project files.",
    builtIn: "review",
    kind: "select",
    options: [
      { value: "review", label: "Review copy" },
      { value: "direct", label: "Direct edits" },
    ],
  },
  {
    key: "commandNetwork",
    label: "Internet access for commands",
    builtIn: false,
    kind: "boolean",
  },
  {
    key: "commandDomains",
    label: "Allowed command sites",
    description:
      "Separate domains with commas. Blank means any site in ChatGPT and Claude Code. With an API key or a local model, commands need at least one.",
    builtIn: "",
    kind: "text",
  },
  {
    key: "contextBudgetBytes",
    label: "Source text limit",
    description: "The most paper text and notes sent with each message.",
    builtIn: 65536,
    kind: "select",
    options: [
      { value: 16384, label: "16 KiB" },
      { value: 65536, label: "64 KiB" },
      { value: 262144, label: "256 KiB" },
      { value: 524288, label: "512 KiB" },
    ],
  },
  {
    key: "webSearch",
    label: "Web search",
    description:
      "Lets the assistant search the web, read public pages, and download files where it can change files.",
    builtIn: false,
    kind: "boolean",
  },
];

export function formatAccessValue(row: AccessRow, value: unknown): string {
  if (value === undefined || value === null) return "—";
  if (row.kind === "boolean") return value === true ? "Allowed" : "Blocked";
  if (row.kind === "text" && !value) return "None listed";
  const option = row.options?.find((candidate) => candidate.value === value);
  return option?.label ?? String(value);
}

export function scopeValue(
  key: AccessKey,
  scope: AccessScope,
  bodies: {
    global: Record<string, unknown>;
    workspace: Record<string, unknown> | null;
    conversation: Record<string, unknown>;
  },
): unknown {
  if (scope === "builtIn")
    return ACCESS_ROWS.find((row) => row.key === key)?.builtIn;
  const body =
    scope === "global"
      ? bodies.global
      : scope === "workspace"
        ? bodies.workspace
        : bodies.conversation;
  const value = body?.[key];
  return value === null ? undefined : value;
}

/** What a scope that sets nothing follows: the nearest value before it. */
export function inheritedValue(
  key: AccessKey,
  scope: AccessScope,
  bodies: Parameters<typeof scopeValue>[2],
): unknown {
  const before = ACCESS_SCOPES.slice(
    0,
    ACCESS_SCOPES.findIndex((item) => item.id === scope),
  );
  return before
    .map((item) => scopeValue(key, item.id, bodies))
    .filter((value) => value !== undefined)
    .at(-1);
}

export function winningScope(
  effective: EffectiveHarness,
  key: AccessKey,
): AccessScope {
  const source = effective.valueSources[key];
  return source === "global" ||
    source === "workspace" ||
    source === "conversation"
    ? source
    : "builtIn";
}

export function effectiveAccessValue(
  effective: EffectiveHarness,
  key: AccessKey,
): string | number | boolean {
  switch (key) {
    case "mode":
      return effective.mode;
    case "fileMode":
      return effective.fileMode ?? "review";
    case "commandNetwork":
      return effective.commandNetwork;
    case "commandDomains":
      return effective.capabilities?.commandDomains.join(", ") ?? "";
    case "contextBudgetBytes":
      return effective.contextBudgetBytes;
    case "webSearch":
      return effective.webSearch;
  }
}

export function compactAccessSummary(effective: EffectiveHarness): string {
  const budget = ACCESS_ROWS.find((row) => row.key === "contextBudgetBytes")!;
  return [
    effective.capabilities?.privateFolder
      ? "Private working folder"
      : effective.mode === "edit"
        ? FILE_CHANGES_ALLOWED
        : ACCESS_LEVELS.read,
    effective.commandNetwork
      ? "internet access for commands"
      : "no internet access for commands",
    formatAccessValue(budget, effective.contextBudgetBytes),
  ].join(" · ");
}

export function compactModuleSummary(effective: EffectiveHarness): string {
  // Count the profile's own modules; automatic ones are on in every project.
  const total = effective.preset.modules.length;
  const active = total - effective.unavailableModules.length;
  if (total === 0) return "No tool groups";
  return active === total
    ? `${plural(total, "tool group")} on`
    : `${active} of ${total} tool groups on`;
}

// --- Instructions -----------------------------------------------------------

const MAX_PRESET_INSTRUCTION_BYTES = 256 * 1024;
const LONG_INSTRUCTION_BYTES = 32 * 1024;

export interface InstructionLint {
  level: "warning" | "error";
  message: string;
}

export function byteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

export function lintHarnessInstructions(text: string): InstructionLint[] {
  const hits: InstructionLint[] = [];
  const bytes = byteLength(text);
  if (bytes > MAX_PRESET_INSTRUCTION_BYTES) {
    hits.push({
      level: "error",
      message: "Instructions exceed the 256 KiB limit and cannot be saved.",
    });
  } else if (bytes > LONG_INSTRUCTION_BYTES) {
    hits.push({
      level: "warning",
      message: `These instructions are long (${Math.round(bytes / 1024)} KiB). They go with every message and leave less room for the paper.`,
    });
  }
  if (/<\/?workspace_context/i.test(text)) {
    hits.push({
      level: "warning",
      message:
        "Don’t use <workspace_context> in instructions. Pipeline adds it around sources.",
    });
  }
  if (
    /\{(?:step:|orientation\}|prior_outputs\}|last_output\}|input_path\}|var:|input:)/.test(
      text,
    )
  ) {
    hits.push({
      level: "warning",
      message:
        "Placeholders such as {step:id} only work in review workflows. Here the assistant sees them as written.",
    });
  }
  return hits;
}

export function instructionSections(
  effective: EffectiveHarness,
): InstructionSection[] {
  if (effective.instructionSections?.length)
    return effective.instructionSections;
  return [
    {
      id: "all",
      label: "Instructions",
      text: effective.developerInstructions,
    },
  ];
}

/** Built-in preset instruction blocks offered as insertable starting points. */
export function instructionBlocks(
  presets: HarnessPreset[],
): Array<{ id: string; label: string; text: string }> {
  return presets
    .filter((preset) => preset.builtIn && preset.instructions.trim())
    .map((preset) => ({
      id: preset.id,
      label: preset.name,
      text: preset.instructions.trim(),
    }));
}

export function compactHash(value?: string | null): string {
  return value ? `${value.slice(0, 10)}…${value.slice(-6)}` : "—";
}
