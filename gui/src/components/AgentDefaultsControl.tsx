import ModelPicker from "./ModelPicker";
import type { ReactNode } from "react";
import Button from "../ui/Button";
import Select from "../ui/Select";
import Tooltip from "../ui/Tooltip";
import { providerAvailability } from "../lib/connections";
import { unsetEffortOption, withoutDefaultModel } from "../lib/modelChoice";
import type { DepsReport, Settings } from "../lib/settingsTypes";
import type { ModelCatalog, ModelSelection } from "../lib/reviewModelTypes";
import {
  decodeModelSelection,
  effortOptions,
  encodeModelSelection,
  inheritedModelLabel,
  PROVIDER_LABELS,
  providerTransport,
  type Provider,
} from "../lib/providers";

interface Props {
  agents: string[];
  modelOverrides?: Record<string, ModelSelection>;
  effortOverrides?: Record<string, string>;
  settings: Settings;
  catalogs: Record<string, ModelCatalog>;
  providers: readonly Provider[];
  multi?: boolean;
  /** One column for narrow panels, where side-by-side menus can't show a name. */
  stacked?: boolean;
  /** What readiness last saw; undefined leaves providers unlabeled. */
  dependencies?: DepsReport | null;
  /** Set when this stage can follow the default instead of its own choice. */
  inherit?: { active: boolean; label: string; onSelect: () => void };
  label: string;
  help?: ReactNode;
  disabled?: boolean;
  onChange: (value: {
    agents: string[];
    modelOverrides: Record<string, ModelSelection>;
    effortOverrides: Record<string, string>;
  }) => void;
}

// Provider chips are small toggle Buttons: the chosen one takes the
// selection fill and indicator border, as in ui/foundations.css.
const chipClass =
  "rounded-full transition-colors disabled:cursor-not-allowed disabled:opacity-50";
const chipOn = "border-selection-indicator bg-selection-soft text-ink";
const chipMissing =
  "border-dashed border-line-strong bg-transparent text-ink-muted hover:border-ink-muted";
const chipOff =
  "border-line-strong bg-surface text-ink-muted hover:border-ink-muted";

export default function AgentDefaultsControl({
  agents,
  modelOverrides = {},
  effortOverrides = {},
  settings,
  catalogs,
  providers,
  multi = false,
  stacked = false,
  dependencies,
  inherit,
  label,
  help,
  disabled = false,
  onChange,
}: Props) {
  const inheriting = inherit?.active ?? false;
  const notConnected = (provider: string) =>
    providerAvailability(provider, settings, dependencies) === "missing";
  const updateAgents = (provider: Provider) => {
    const active = agents.includes(provider);
    let next: string[];
    if (multi) {
      if (!inheriting && active && agents.length === 1) return;
      // Leaving the default keeps its provider unless that one was chosen.
      if (inheriting) next = active ? [provider] : [...agents, provider];
      else
        next = active
          ? agents.filter((agent) => agent !== provider)
          : [...agents, provider];
    } else {
      next = [provider];
    }
    onChange({ agents: next, modelOverrides, effortOverrides });
  };

  const updateModel = (provider: Provider, key: string, value: string) => {
    const next = { ...modelOverrides };
    const selection = decodeModelSelection(value);
    if (selection) next[key] = selection;
    else {
      delete next[key];
      // Old settings used the provider name without a transport suffix. If it
      // remains, display resolution immediately resurrects the override.
      delete next[provider];
    }
    onChange({ agents, modelOverrides: next, effortOverrides });
  };

  const updateEffort = (provider: Provider, key: string, value: string) => {
    const next = { ...effortOverrides };
    if (value) next[key] = value;
    else {
      delete next[key];
      delete next[provider];
    }
    onChange({ agents, modelOverrides, effortOverrides: next });
  };

  return (
    <div className="space-y-2.5">
      <div>
        <p
          className={
            stacked
              ? "text-ui-label font-medium text-ink"
              : "text-xs font-medium text-ink"
          }
        >
          {label}
        </p>
        {help && (
          <p
            className={
              stacked
                ? "mt-1 text-ui-meta leading-5 text-ink-muted"
                : "mt-0.5 text-ui-label leading-4 text-ink-muted"
            }
          >
            {help}
          </p>
        )}
      </div>
      <div
        role="group"
        aria-label={`${label} providers`}
        className="flex flex-wrap gap-1.5"
      >
        {inherit && (
          <Button
            size="sm"
            aria-pressed={inheriting}
            disabled={disabled}
            onClick={inherit.onSelect}
            className={`${chipClass} ${inheriting ? chipOn : chipOff}`}
          >
            {inherit.label}
          </Button>
        )}
        {providers.map((provider) => {
          const active = !inheriting && agents.includes(provider);
          const missing = notConnected(provider);
          const chip = (
            <Button
              key={provider}
              size="sm"
              aria-pressed={active}
              disabled={disabled}
              onClick={() => updateAgents(provider)}
              className={
                stacked
                  ? `min-h-8 transition-colors disabled:opacity-50 ${active ? chipOn : missing ? "border-dashed border-line-strong text-ink-muted hover:border-ink-muted" : "border-line bg-surface text-ink-muted hover:border-line-strong hover:text-ink"}`
                  : `${chipClass} ${active ? chipOn : missing ? chipMissing : chipOff}`
              }
            >
              {PROVIDER_LABELS[provider]}
            </Button>
          );
          return missing ? (
            <Tooltip key={provider} label="Not connected">
              {chip}
            </Tooltip>
          ) : (
            chip
          );
        })}
      </div>
      <div className="space-y-2">
        {(inheriting ? [] : agents).map((providerName) => {
          const provider = providerName as Provider;
          const transport = providerTransport(settings, provider);
          const key = `${provider}:${transport}`;
          const selection = modelOverrides[key] ?? modelOverrides[provider];
          const value =
            selection?.mode === "automatic"
              ? "inherit"
              : encodeModelSelection(selection);
          const catalog = catalogs[provider];
          const modelSettings =
            selection?.mode === "automatic"
              ? withoutDefaultModel(settings)
              : settings;
          // Roles aren't offered here, but a saved one must keep its real name.
          const savedRole =
            selection?.mode === "role"
              ? catalog?.roles.find((role) => role.id === selection.role)
              : undefined;
          const efforts =
            provider === "claude"
              ? effortOptions(catalog, selection, [
                  "low",
                  "medium",
                  "high",
                  "max",
                ])
              : provider === "codex"
                ? effortOptions(catalog, selection, ["low", "medium", "high"])
                : [];
          return (
            <div
              key={provider}
              className={
                stacked
                  ? "grid grid-cols-1 gap-2"
                  : "flex flex-wrap items-center gap-2 rounded-md border border-line px-2.5 py-2"
              }
            >
              {(!stacked || multi) && (
                <span className="min-w-16 truncate text-ui-label font-medium text-ink">
                  {PROVIDER_LABELS[provider]}
                </span>
              )}
              <div
                className={`grid min-w-0 flex-1 basis-64 gap-1.5 ${efforts.length && !stacked ? "grid-cols-[repeat(auto-fit,minmax(min(100%,10rem),1fr))]" : "grid-cols-1"}`}
              >
                <label
                  className={
                    stacked
                      ? "grid min-w-0 gap-1.5 text-ui-label text-ink-muted"
                      : "contents"
                  }
                >
                  {stacked && <span>Model</span>}
                  <ModelPicker
                    label={`${label} ${PROVIDER_LABELS[provider]} model`}
                    value={value}
                    catalog={catalog}
                    disabled={disabled}
                    prefix="pinned:"
                    automaticValue="inherit"
                    automaticLabel={inheritedModelLabel(
                      modelSettings,
                      provider,
                      catalog,
                    )}
                    savedLabel={
                      savedRole
                        ? `${savedRole.label} · ${savedRole.model}`
                        : undefined
                    }
                    onChange={(next) => updateModel(provider, key, next)}
                  />
                </label>
                {!!efforts.length && (
                  <label
                    className={
                      stacked
                        ? "grid min-w-0 gap-1.5 text-ui-label text-ink-muted"
                        : "contents"
                    }
                  >
                    {stacked && <span>Thinking</span>}
                    <Select
                      size={stacked ? "md" : "sm"}
                      label={`${label} ${PROVIDER_LABELS[provider]} thinking`}
                      value={
                        effortOverrides[key] ?? effortOverrides[provider] ?? ""
                      }
                      disabled={disabled}
                      className={stacked ? "w-full min-w-0" : "min-w-0"}
                      options={[
                        {
                          value: "",
                          label: unsetEffortOption(
                            settings,
                            provider,
                            catalog,
                            selection,
                          ),
                        },
                        ...efforts.map((effort) => ({
                          value: effort,
                          label:
                            effort.charAt(0).toUpperCase() + effort.slice(1),
                        })),
                      ]}
                      onChange={(next) => updateEffort(provider, key, next)}
                    />
                  </label>
                )}
              </div>
              {notConnected(provider) && (
                <p className="col-span-full text-xs text-warning">
                  Not connected. Connect it in Settings → Models.
                </p>
              )}
            </div>
          );
        })}
      </div>
    </div>
  );
}
