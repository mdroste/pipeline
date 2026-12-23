import ModelPicker from "../ModelPicker";
import Select from "../../ui/Select";
import { providerFamilies } from "../../lib/connections";
import {
  effortOptions,
  PROVIDER_LABELS,
  withDefaultConnection,
  withDefaultProvider,
  type Provider,
} from "../../lib/providers";
import type { DepsReport, Settings } from "../../lib/settingsTypes";
import type { ModelCatalog } from "../../lib/reviewModelTypes";
import {
  unsetEffortLabel,
  unsetEffortOption,
  unsetModelOption,
  withoutDefaultModel,
} from "../../lib/modelChoice";
import { SectionHeader, selectClass } from "./controls";
import {
  ModelConnectionField,
  SETTINGS_PROVIDERS,
} from "./ModelConnectionSettings";

const labelClass = "flex min-w-0 flex-col gap-1 text-xs text-ink-muted";

/**
 * One provider, model, and thinking level for Reviews and new conversations.
 * Reviews follow it live; a conversation copies it when created, so changing
 * it never moves one that has already started.
 */
export default function DefaultModelSettings({
  comparison = false,
  settings,
  setSettings,
  catalogs,
  catalogBlocked,
  dependencies,
}: {
  comparison?: boolean;
  settings: Settings;
  setSettings: (s: Settings) => void;
  catalogs: Record<string, ModelCatalog>;
  catalogBlocked: Record<string, boolean>;
  dependencies?: DepsReport | null;
}) {
  const chosen = Boolean(settings.default_model_chosen);
  const provider = settings.preferred_provider;
  const local = provider === "local";
  const model = (local ? settings.local_model : settings.default_model) ?? "";
  const catalog = catalogBlocked[provider] ? undefined : catalogs[provider];
  const providerDefaults = withoutDefaultModel(settings);
  const efforts = (next: string) =>
    next ? effortOptions(catalog, { mode: "pinned", model: next }, []) : [];
  const supported = efforts(model);

  const chooseModel = (next: string) =>
    setSettings({
      ...settings,
      ...(local ? { local_model: next } : { default_model: next }),
      default_effort: efforts(next).includes(settings.default_effort ?? "")
        ? settings.default_effort
        : "",
      default_model_chosen: true,
    });

  return (
    <>
      <SectionHeader
        title={comparison ? "Comparison model" : "Default model"}
        description={
          comparison ? undefined : "Used for reviews and new conversations."
        }
      />
      <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,16rem),1fr))] gap-3">
        <label className={labelClass}>
          Provider
          <Select
            label="Default provider"
            className={selectClass}
            placeholder="Choose a provider"
            value={chosen ? provider : ""}
            onChange={(next) =>
              setSettings(withDefaultProvider(settings, next as Provider))
            }
            options={providerFamilies.map(({ id }) => ({
              value: id,
              label: SETTINGS_PROVIDERS[id].label,
            }))}
          />
        </label>
        {chosen && (
          <ModelConnectionField
            provider={provider as Provider}
            settings={settings}
            dependencies={dependencies}
            ariaLabel="Default connection"
            showSetup
            onChange={(id) => setSettings(withDefaultConnection(settings, id))}
          />
        )}
      </div>
      <div className="mt-3 grid grid-cols-[repeat(auto-fit,minmax(min(100%,10rem),1fr))] gap-2">
        <label className={labelClass}>
          Model
          <ModelPicker
            label="Default model"
            value={model}
            catalog={catalog}
            disabled={!chosen}
            onChange={chooseModel}
            automaticLabel={
              local
                ? "Automatic"
                : unsetModelOption(providerDefaults, provider, catalog)
            }
          />
        </label>
        <label className={labelClass}>
          Thinking
          <Select
            label="Default thinking"
            className={selectClass}
            value={settings.default_effort ?? ""}
            disabled={!chosen || !supported.length}
            onChange={(effort) =>
              setSettings({ ...settings, default_effort: effort })
            }
            options={[
              {
                value: "",
                label: unsetEffortOption(
                  providerDefaults,
                  provider,
                  catalog,
                  model ? { mode: "pinned", model } : undefined,
                ),
                description: unsetEffortLabel(
                  providerDefaults,
                  provider,
                  catalog,
                  model ? { mode: "pinned", model } : undefined,
                ),
              },
              ...supported.map((effort) => ({
                value: effort,
                label: effort.charAt(0).toUpperCase() + effort.slice(1),
              })),
            ]}
          />
        </label>
      </div>
      {!chosen ? (
        <p className="settings-row-description mt-2">
          {provider === "codex"
            ? "Until you choose, reviews and new conversations use ChatGPT."
            : `Until you choose, reviews use ${
                PROVIDER_LABELS[provider as Provider] ?? provider
              } and new conversations start on ChatGPT.`}
        </p>
      ) : (
        !model && (
          <p className="settings-row-description mt-2">
            Choose a model to set a thinking level.
          </p>
        )
      )}
    </>
  );
}
