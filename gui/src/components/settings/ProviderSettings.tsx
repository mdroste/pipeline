import ModelPicker from "../ModelPicker";
import { useState } from "react";

import type { DepsReport, Settings } from "../../lib/settingsTypes";
import type { ModelCatalog } from "../../lib/reviewModelTypes";

import Checkbox from "../../ui/Checkbox";
import Field from "../../ui/Field";
import Fold from "../../ui/Fold";
import SectionHeading from "../../ui/SectionHeading";
import SettingRow from "../../ui/SettingRow";
import { API_BILLING } from "../../lib/connections";
import { plural } from "../../lib/format";
import { PROVIDER_LABELS } from "../../lib/providers";
import {
  CLAUDE_PLAN_EFFECT,
  CLAUDE_PLAN_STATEMENT,
  claudePlanAnswer,
  claudePlanConfirmed,
} from "../../lib/claudePlanNotice";
import { ClaudePlanRulesLink } from "../ClaudePlanDialog";
import LocalModelList from "../local-models/LocalModelList";
import CredentialField from "./CredentialField";
import LocalServerUrl from "./LocalServerUrl";
import ConnectionStatus from "./ConnectionStatus";
import { ProviderConnectionSettings } from "./ModelConnectionSettings";
import { ReviewSaveFeedback } from "./SaveState";

import WorkflowCodexConnection from "../WorkflowCodexConnection";
import ChatgptConnection from "../ChatgptConnection";
import useChatgptAccount from "./useChatgptAccount";

import {
  SettingsCard,
  ProviderHeader,
  CatalogStatus,
  SettingSelect,
  Toggle,
} from "./controls";

const CONTEXT_SIZES = [16, 32, 64, 128, 256].map((thousands) => ({
  value: thousands * 1024,
  label: `${thousands}K tokens`,
}));

/** The sizes offered, with one saved another way kept in the list. */
function contextSizes(current: number) {
  const sizes = [{ value: 0, label: "Server’s setting" }, ...CONTEXT_SIZES];
  if (!sizes.some((size) => size.value === current))
    sizes.push({
      value: current,
      label: plural(current, "token"),
    });
  return sizes;
}

/** The Local models card: its connection, the models here, and a typed-in
 *  server. Check connection also looks through this computer's apps again. */
export function LocalProviderSection({
  settings,
  setSettings,
  catalogs,
  catalogBlocked,
  catalogLoading,
  loadCatalog,
}: {
  settings: Settings;
  setSettings: (s: Settings) => void;
  catalogs: Record<string, ModelCatalog>;
  catalogBlocked: Record<string, boolean>;
  catalogLoading: Record<string, boolean>;
  discoveryInputChanged: Record<string, boolean>;
  loadCatalog: (
    provider: string,
    settings: Settings,
    refresh?: boolean,
  ) => Promise<void>;
}) {
  const localCatalog = catalogBlocked.local ? undefined : catalogs.local;
  // The typed-in server is an app the list already shows, so its models need
  // no second picker.
  const [listed, setListed] = useState(false);
  const [checks, setChecks] = useState(0);
  const refresh = () => void loadCatalog("local", settings, true);

  return (
    <>
      <ProviderHeader
        name="Local models"
        description="Models on this computer or a server you run."
      >
        <ConnectionStatus
          provider="local"
          settings={settings}
          catalog={catalogs.local}
          loading={catalogLoading.local}
          blocked={catalogBlocked.local}
          onCheck={() => {
            setChecks((count) => count + 1);
            return loadCatalog("local", settings, true);
          }}
        />
      </ProviderHeader>
      <div className="mt-3 space-y-3">
        <LocalModelList
          serverUrl={settings.local_base_url}
          checks={checks}
          value={settings.local_model}
          onChange={(local_model) => setSettings({ ...settings, local_model })}
          onSources={(sources) =>
            setListed(
              sources.some((source) =>
                source.models.some(({ id }) => id && !id.includes("::")),
              ),
            )
          }
          onRefresh={refresh}
        />
        <SettingRow
          label="Context size"
          description="How much text the model reads at once. A larger size needs more memory."
        >
          <SettingSelect
            label="Context size"
            value={settings.local_context_tokens ?? 0}
            options={contextSizes(settings.local_context_tokens ?? 0)}
            onChange={(local_context_tokens) =>
              setSettings({ ...settings, local_context_tokens })
            }
          />
        </SettingRow>
        <Toggle
          label="Keep this computer awake during local reviews"
          checked={settings.local_keep_awake ?? false}
          onChange={(local_keep_awake) =>
            setSettings({ ...settings, local_keep_awake })
          }
        />
        <section className="settings-provider-scope space-y-3">
          <SectionHeading level={3} look="label">
            Connect a server
          </SectionHeading>
          <p className="settings-row-description">
            For llama.cpp, vLLM, or a server on another computer.
          </p>
          <LocalServerUrl settings={settings} setSettings={setSettings} />
          <CredentialField
            label="Local API key"
            settingKey="local_api_key"
            value={settings.local_api_key}
            onSave={(value) =>
              setSettings({ ...settings, local_api_key: value })
            }
          />
          {!listed && (
            <Field label="Model">
              {(field) => (
                <>
                  <ModelPicker
                    id={field.id}
                    label="Local Model"
                    value={settings.local_model}
                    catalog={localCatalog}
                    disabled={catalogBlocked.local}
                    automaticLabel="Select a model…"
                    onChange={(local_model) =>
                      setSettings({ ...settings, local_model })
                    }
                  />
                  <CatalogStatus
                    blocked={catalogBlocked.local}
                    catalog={localCatalog}
                    loading={catalogLoading.local}
                  />
                </>
              )}
            </Field>
          )}
        </section>
      </div>
    </>
  );
}

export function ProvidersSection({
  settings,
  setSettings,
  onCodexAccountChange,
  onCodexStatusChange,
  catalogs,
  catalogLoading,
  catalogBlocked,
  loadCatalog,
  dependencies,
}: {
  settings: Settings;
  setSettings: (s: Settings) => void;
  onCodexAccountChange: () => void;
  onCodexStatusChange?: () => void;
  catalogs: Record<string, ModelCatalog>;
  catalogLoading: Record<string, boolean>;
  catalogBlocked: Record<string, boolean>;
  loadCatalog: (
    provider: string,
    settings: Settings,
    refresh?: boolean,
  ) => Promise<void>;
  dependencies?: DepsReport | null;
}) {
  // Read here, so a change of account reaches the reviews part of the card.
  const chatgpt = useChatgptAccount({
    onAccountChange: onCodexAccountChange,
    onStatusChange: onCodexStatusChange,
  });
  const check = (provider: string) => (
    <ConnectionStatus
      provider={provider}
      settings={settings}
      catalog={catalogs[provider]}
      loading={catalogLoading[provider]}
      blocked={catalogBlocked[provider]}
      onCheck={() => loadCatalog(provider, settings, true)}
      dependencies={dependencies}
    />
  );
  return (
    <>
      <SettingsCard id="anthropic-provider">
        <ProviderHeader name={PROVIDER_LABELS.claude} company="Anthropic">
          {check("claude")}
        </ProviderHeader>
        <ProviderConnectionSettings
          provider="claude"
          settings={settings}
          setSettings={setSettings}
          dependencies={dependencies}
        />
        {settings.claude_access_mode === "api" ? (
          <CredentialField
            label="Anthropic API key"
            settingKey="anthropic_api_key"
            keyUrl="https://console.anthropic.com/settings/keys"
            value={settings.anthropic_api_key}
            onSave={(value) =>
              setSettings({ ...settings, anthropic_api_key: value })
            }
          />
        ) : (
          <p className="settings-row-description mt-3">
            {settings.claude_access_mode === "code_api" ? (
              <>
                Sign in through Claude Code with{" "}
                <code>claude auth login --console</code> in Terminal. If
                offered, choose “Create an API key.”
              </>
            ) : (
              <>
                Sign in with <code>claude auth login</code> in Terminal.
                Pipeline never switches to API billing.
              </>
            )}
          </p>
        )}
        {/* Shown for every connection: a conversation can use a Claude plan
            whichever connection reviews use. */}
        <div
          id="claude-plan-notice"
          tabIndex={-1}
          className="settings-anchor mt-3"
        >
          <Checkbox
            label={CLAUDE_PLAN_STATEMENT}
            description={
              <>
                {CLAUDE_PLAN_EFFECT} <ClaudePlanRulesLink />
              </>
            }
            checked={claudePlanConfirmed(settings)}
            onChange={(confirmed) =>
              setSettings({ ...settings, ...claudePlanAnswer(confirmed) })
            }
          />
        </div>
        <ReviewSaveFeedback />
      </SettingsCard>
      <SettingsCard id="openai-provider">
        {/* No status here: the account and reviews below each have their own. */}
        <ProviderHeader name={PROVIDER_LABELS.codex} company="OpenAI" />
        <section
          id="workspace-provider"
          tabIndex={-1}
          className="settings-anchor settings-provider-scope"
        >
          <SectionHeading level={3} look="label" className="mb-1">
            ChatGPT account
          </SectionHeading>
          <ChatgptConnection account={chatgpt} />
        </section>
        <section className="settings-provider-scope">
          <div className="settings-provider-header">
            <SectionHeading level={3} look="label" className="mb-1 flex-1">
              Reviews
            </SectionHeading>
            {(settings.codex_access_mode === "api" ||
              settings.codex_backend === "legacy_cli") &&
              check("codex")}
          </div>
          <ProviderConnectionSettings
            provider="codex"
            settings={settings}
            setSettings={setSettings}
            dependencies={dependencies}
          />
          {settings.codex_access_mode !== "api" ? (
            <>
              {settings.codex_backend !== "legacy_cli" && (
                <WorkflowCodexConnection onStatusChange={onCodexStatusChange} />
              )}
              <Fold title="Advanced connection settings" className="mt-3">
                <SettingRow
                  label="Reviews connection"
                  description="Use the older terminal connection only if reviews can’t start with the standard one."
                >
                  <SettingSelect
                    label="Reviews connection"
                    value={settings.codex_backend ?? "app_server"}
                    onChange={(codex_backend) =>
                      setSettings({
                        ...settings,
                        codex_backend,
                        codex_backend_preference_version: 1,
                      })
                    }
                    options={[
                      {
                        value: "app_server",
                        label: "Standard · Default",
                      },
                      {
                        value: "legacy_cli",
                        label: "Terminal sign-in (older)",
                      },
                    ]}
                  />
                </SettingRow>
                {settings.codex_backend === "legacy_cli" && (
                  <p className="settings-row-description mt-3">
                    This uses your terminal’s account. Run{" "}
                    <code>codex login</code> in a terminal to sign in. The
                    terminal sign-in can read files outside the review’s
                    selected folders, so use it only with documents you trust.
                  </p>
                )}
              </Fold>
            </>
          ) : (
            <CredentialField
              label="OpenAI API key"
              settingKey="openai_api_key"
              keyUrl="https://platform.openai.com/api-keys"
              value={settings.openai_api_key}
              onSave={(value) =>
                setSettings({ ...settings, openai_api_key: value })
              }
            />
          )}
          <ReviewSaveFeedback />
        </section>
      </SettingsCard>
      <SettingsCard id="google-provider">
        <ProviderHeader name={PROVIDER_LABELS.antigravity} company="Google">
          {check("antigravity")}
        </ProviderHeader>
        <p className="settings-row-description">{API_BILLING}</p>
        <CredentialField
          label="Gemini API key"
          settingKey="google_api_key"
          keyUrl="https://aistudio.google.com/apikey"
          value={settings.google_api_key}
          onSave={(value) =>
            setSettings({ ...settings, google_api_key: value })
          }
        />
        <ReviewSaveFeedback />
      </SettingsCard>
    </>
  );
}
