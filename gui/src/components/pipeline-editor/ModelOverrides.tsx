import { reviewConnectionLabel } from "../../lib/connections";
import { memo, useState } from "react";
import {
  modelDisplayName,
  unsetEffortLabel,
  unsetEffortOption,
  unsetModelOption,
  unsetModelSummary,
  withoutDefaultModel,
} from "../../lib/modelChoice";
import type { ModelCatalog, ModelSelection } from "../../lib/reviewModelTypes";
import type { Settings } from "../../lib/settingsTypes";
import type { StepConfig } from "../../lib/workflowTypes";
import Select from "../../ui/Select";
import {
  decodeModelSelection,
  defaultParallelAgents,
  defaultSequentialAgent,
  effortOptions,
  encodeModelSelection,
  providerTransport,
} from "../../lib/providers";

function ModelOverrides({
  step,
  settings,
  catalogs,
  onChange,
}: {
  step: StepConfig;
  settings: Settings | null;
  catalogs: Record<string, ModelCatalog>;
  onChange: (patch: Partial<StepConfig>) => void;
}) {
  const hasOverride = !!(
    step.model ||
    step.effort ||
    Object.keys(step.model_overrides ?? {}).length ||
    Object.keys(step.effort_overrides ?? {}).length
  );
  const [open, setOpen] = useState(hasOverride);
  // A step without its own agents runs on the Settings default for its phase.
  const defaultAgents = !settings
    ? ["claude"]
    : step.phase === "parallel"
      ? defaultParallelAgents(settings)
      : [defaultSequentialAgent(settings)];
  const providers = Array.from(
    new Set(
      (step.agents?.length ? step.agents : defaultAgents).map(
        (provider) => provider || "claude",
      ),
    ),
  );

  const transportFor = (provider: string): "cli" | "api" =>
    settings ? providerTransport(settings, provider) : "api";

  // Mirrors apply_agent_defaults: only a step that leaves its agents empty
  // takes the Settings stage's model and thinking choices.
  const stage =
    step.phase === "parallel" ? "Parallel review" : "Sequential steps";
  const stageModels = !settings
    ? undefined
    : step.phase === "parallel"
      ? settings.default_parallel_model_overrides
      : settings.default_sequential_model_overrides;
  const stageEfforts = !settings
    ? undefined
    : step.phase === "parallel"
      ? settings.default_parallel_effort_overrides
      : settings.default_sequential_effort_overrides;
  const usesStage = !step.agents?.length;

  const inheritedModel = (
    provider: string,
    key: string,
    explicitAutomatic: boolean,
  ): string => {
    if (!settings) return "Not set";
    const catalog = catalogs[provider];
    // A saved Automatic choice skips the Settings stage and step model.
    if (explicitAutomatic)
      return unsetModelOption(withoutDefaultModel(settings), provider, catalog);
    if (step.model) return `${modelDisplayName(catalog, step.model)} (step)`;
    const staged = usesStage
      ? (stageModels?.[key] ?? stageModels?.[provider])
      : undefined;
    if (staged?.mode === "pinned")
      return `${modelDisplayName(catalog, staged.model)} (settings)`;
    if (staged?.mode === "role")
      return `${catalog?.roles.find((role) => role.id === staged.role)?.label ?? staged.role} (settings)`;
    return unsetModelOption(settings, provider, catalog);
  };

  const inheritedEffort = (
    provider: string,
    key: string,
    selection: ModelSelection | undefined,
    compact = false,
  ): string => {
    if (!settings) return "Not set";
    const capitalized = (value: string) =>
      value.charAt(0).toUpperCase() + value.slice(1);
    if (step.effort)
      return compact
        ? `${capitalized(step.effort)} (step)`
        : `This step: ${capitalized(step.effort)}`;
    const staged = usesStage
      ? stageEfforts?.[key] || stageEfforts?.[provider]
      : undefined;
    if (staged)
      return compact
        ? `${capitalized(staged)} (settings)`
        : `Settings → ${stage}: ${capitalized(staged)}`;
    return (compact ? unsetEffortOption : unsetEffortLabel)(
      settings,
      provider,
      catalogs[provider],
      selection,
    );
  };

  // The model an inherited choice resolves to, shown under that choice.
  const modelSummary = (
    provider: string,
    inherited: ModelSelection | undefined,
  ): string | undefined => {
    const catalog = catalogs[provider];
    if (inherited?.mode === "pinned") return inherited.model;
    if (inherited?.mode === "role")
      return (
        catalog?.roles.find((role) => role.id === inherited.role)?.model ??
        inherited.role
      );
    if (!settings) return undefined;
    return unsetModelSummary(
      inherited?.mode === "automatic"
        ? withoutDefaultModel(settings)
        : settings,
      provider,
      catalog,
    );
  };

  const updateModel = (key: string, value: string) => {
    const next = { ...(step.model_overrides ?? {}) };
    const selection = decodeModelSelection(value);
    if (selection) next[key] = selection;
    else delete next[key];
    onChange({ model: "", model_overrides: next });
  };

  const updateEffort = (key: string, value: string) => {
    const next = { ...(step.effort_overrides ?? {}) };
    if (value) next[key] = value;
    else delete next[key];
    onChange({ effort: "", effort_overrides: next });
  };

  return (
    <div>
      <button
        type="button"
        onClick={() => setOpen(!open)}
        className="text-ui-label text-ink-muted hover:text-ink flex items-center gap-1"
      >
        <span>{open ? "▾" : "▸"}</span>
        <span>Model overrides</span>
        {hasOverride && !open && (
          <span className="text-ui-meta text-ink-muted font-mono ml-1">
            {[
              step.model,
              step.effort,
              ...Object.entries(step.model_overrides ?? {}).map(
                ([key, selection]) =>
                  `${key}=${selection.mode === "automatic" ? "auto" : selection.mode === "role" ? selection.role : selection.model}`,
              ),
            ]
              .filter(Boolean)
              .join(" / ")}
          </span>
        )}
      </button>
      {open && (
        <div className="mt-2 space-y-2 pl-3 border-l-2 border-line">
          <p className="text-ui-meta text-ink-muted leading-relaxed">
            Keep what this step inherits, or choose a model role or a model by
            name.
          </p>
          {providers.map((provider) => {
            const key = `${provider}:${transportFor(provider)}`;
            const catalog = catalogs[provider];
            const selection = step.model_overrides?.[key];
            const effectiveSelection =
              selection ??
              step.model_overrides?.[provider] ??
              (step.model
                ? { mode: "pinned" as const, model: step.model }
                : usesStage
                  ? (stageModels?.[key] ?? stageModels?.[provider])
                  : undefined);
            const value =
              selection?.mode === "automatic"
                ? "inherit"
                : encodeModelSelection(selection);
            const known =
              value === "inherit" ||
              catalog?.roles.some((role) => value === `role:${role.id}`) ||
              catalog?.models.some((model) => value === `pinned:${model.id}`);
            const efforts = effortOptions(
              catalog,
              effectiveSelection,
              provider === "claude"
                ? ["low", "medium", "high", "max"]
                : provider === "codex"
                  ? ["low", "medium", "high"]
                  : provider === "antigravity" &&
                      transportFor(provider) === "cli"
                    ? ["low", "medium", "high"]
                    : [],
            );
            return (
              <div key={key} className="space-y-1.5">
                <div className="ui-section-label">
                  {reviewConnectionLabel(provider, transportFor(provider))}
                </div>
                <Select
                  size="sm"
                  label={`${provider} ${transportFor(provider)} model override`}
                  className="w-full"
                  value={value}
                  onChange={(next) => updateModel(key, next)}
                  options={[
                    {
                      value: "inherit",
                      label: inheritedModel(
                        provider,
                        key,
                        selection?.mode === "automatic",
                      ),
                      description: modelSummary(
                        provider,
                        selection?.mode === "automatic"
                          ? selection
                          : (step.model_overrides?.[provider] ??
                              (step.model
                                ? { mode: "pinned", model: step.model }
                                : usesStage
                                  ? (stageModels?.[key] ??
                                    stageModels?.[provider])
                                  : undefined)),
                      ),
                    },
                    ...(catalog?.roles ?? []).map((role) => ({
                      value: `role:${role.id}`,
                      label: `${role.label} — ${role.model}`,
                      group: "Stable roles",
                    })),
                    ...(catalog?.models ?? []).map((model) => ({
                      value: `pinned:${model.id}`,
                      label: model.display_name || model.id,
                      disabled: model.deprecated,
                      group: "Pin exact model",
                    })),
                    ...(known
                      ? []
                      : [
                          {
                            value,
                            label: "Saved selection (not currently listed)",
                          },
                        ]),
                  ]}
                />
                {!!efforts.length && (
                  <Select
                    size="sm"
                    label={`${provider} ${transportFor(provider)} effort override`}
                    className="w-full"
                    value={step.effort_overrides?.[key] ?? ""}
                    onChange={(next) => updateEffort(key, next)}
                    options={[
                      {
                        value: "",
                        label: inheritedEffort(
                          provider,
                          key,
                          effectiveSelection,
                          true,
                        ),
                        description: inheritedEffort(
                          provider,
                          key,
                          effectiveSelection,
                        ),
                      },
                      ...efforts.map((effort) => ({
                        value: effort,
                        label: effort.charAt(0).toUpperCase() + effort.slice(1),
                      })),
                    ]}
                  />
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

// --- Calibrate a synthesis step from rejected issues (Release 1.4) ---

export default memo(ModelOverrides);
