import ModelPicker from "../ModelPicker";
import ThinkingSelect from "../ThinkingSelect";
import Field from "../../ui/Field";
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
import { ModelConnectionField } from "./ModelConnectionSettings";

/**
 * One provider, model, and thinking level for Reviews and new conversations.
 * Reviews follow it live; a conversation copies it when created, so changing
 * it never moves one that has already started.
 */
export default function DefaultModelSettings({
  settings,
  setSettings,
  catalogs,
  catalogBlocked,
  dependencies,
}: {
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
        title="Default model"
        description="Used for reviews and new conversations."
      />
      <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,16rem),1fr))] gap-3">
        <Field label="Provider">
          {(field) => (
            <Select
              id={field.id}
              label="Default provider"
              className={selectClass}
              placeholder="Choose a provider"
              value={chosen ? provider : ""}
              onChange={(next) =>
                setSettings(withDefaultProvider(settings, next as Provider))
              }
              options={providerFamilies.map(({ id, label }) => ({
                value: id,
                label,
              }))}
            />
          )}
        </Field>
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
        <Field label="Model">
          {(field) => (
            <ModelPicker
              id={field.id}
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
          )}
        </Field>
        <Field label="Thinking">
          {(field) => (
            <ThinkingSelect
              id={field.id}
              label="Default thinking"
              className={selectClass}
              value={settings.default_effort ?? ""}
              levels={supported}
              loaded={!!catalog}
              unset={{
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
              }}
              disabled={!chosen || !supported.length}
              onChange={(effort) =>
                setSettings({ ...settings, default_effort: effort })
              }
            />
          )}
        </Field>
      </div>
      {!chosen && (
        <p className="settings-row-description mt-2">
          {provider === "codex"
            ? "Until you choose, reviews and new conversations use ChatGPT."
            : `Until you choose, reviews use ${
                PROVIDER_LABELS[provider as Provider] ?? provider
              } and new conversations start on ChatGPT.`}
        </p>
      )}
    </>
  );
}
