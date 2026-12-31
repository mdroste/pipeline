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
import Fold from "../../ui/Fold";
import SectionHeading from "../../ui/SectionHeading";
import Select from "../../ui/Select";
import { effortLabel } from "../../lib/thinkingLevels";
import ThinkingSelect from "../ThinkingSelect";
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
  // Clearing the last override must not close the fold under the pointer.
  const [startsOpen] = useState(
    () =>
      !!(
        step.model ||
        step.effort ||
        Object.keys(step.model_overrides ?? {}).length ||
        Object.keys(step.effort_overrides ?? {}).length
      ),
  );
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
    // As `effort_for` in pipeline_config/step.rs reads them: an effort for
    // the provider as a whole comes before the step's single one.
    const own = step.effort_overrides?.[provider]?.trim() || step.effort;
    if (own)
      return compact
        ? `${effortLabel(own)} (step)`
        : `This step: ${effortLabel(own)}`;
    const staged = usesStage
      ? stageEfforts?.[key] || stageEfforts?.[provider]
      : undefined;
    if (staged)
      return compact
        ? `${effortLabel(staged)} (settings)`
        : `Settings → ${stage}: ${effortLabel(staged)}`;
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
    <Fold
      title="Model overrides"
      detail={
        [
          step.model,
          step.effort,
          ...Object.entries(step.model_overrides ?? {}).map(
            ([key, selection]) =>
              `${key}=${selection.mode === "automatic" ? "auto" : selection.mode === "role" ? selection.role : selection.model}`,
          ),
          ...Object.entries(step.effort_overrides ?? {}).map(
            ([key, effort]) => `${key}=${effort}`,
          ),
        ]
          .filter(Boolean)
          .join(" / ") || undefined
      }
      open={startsOpen}
    >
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
              : provider === "antigravity" && transportFor(provider) === "cli"
                ? ["low", "medium", "high"]
                : [],
        );
        return (
          <div key={key} className="space-y-1.5">
            <SectionHeading level={4} look="label">
              {reviewConnectionLabel(provider, transportFor(provider))}
            </SectionHeading>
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
                              ? (stageModels?.[key] ?? stageModels?.[provider])
                              : undefined)),
                  ),
                },
                ...(catalog?.roles ?? []).map((role) => ({
                  value: `role:${role.id}`,
                  label: `${role.label} (${role.model})`,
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
              <ThinkingSelect
                size="sm"
                label={`${provider} ${transportFor(provider)} thinking`}
                className="w-full"
                value={step.effort_overrides?.[key] ?? ""}
                levels={efforts}
                unset={{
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
                }}
                onChange={(next) => updateEffort(key, next)}
              />
            )}
          </div>
        );
      })}
    </Fold>
  );
}

export default memo(ModelOverrides);
