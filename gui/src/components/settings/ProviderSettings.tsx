import ModelPicker from "../ModelPicker";
import { useState } from "react";

import { open as openUrl } from "@tauri-apps/plugin-shell";
import type { DepsReport, Settings } from "../../lib/settingsTypes";
import type { ModelCatalog } from "../../lib/reviewModelTypes";

import Checkbox from "../../ui/Checkbox";
import Notice from "../../ui/Notice";
import {
  CLAUDE_PLAN_EFFECT,
  CLAUDE_PLAN_STATEMENT,
  claudePlanAnswer,
  claudePlanConfirmed,
} from "../../lib/claudePlanNotice";
import { ClaudePlanRulesLink } from "../ClaudePlanDialog";
import CredentialField from "./CredentialField";
import LocalServerUrl from "./LocalServerUrl";
import ConnectionStatus from "./ConnectionStatus";
import { ProviderConnectionSettings } from "./ModelConnectionSettings";
import { ReviewSaveFeedback } from "./SaveState";

import WorkflowCodexConnection from "../WorkflowCodexConnection";
import ChatgptConnection from "../ChatgptConnection";
import ConnectionPill from "./ConnectionPill";
import useChatgptAccount from "./useChatgptAccount";
import { chatgptConnectionState } from "../../lib/connectionStatus";

import {
  SettingsCard,
  ProviderHeader,
  CatalogStatus,
  Field,
  SettingSelect,
} from "./controls";
import { workbenchErrorMessage } from "../../lib/workbenchError";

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
      label: `${current.toLocaleString("en-US")} tokens`,
    });
  return sizes;
}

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
  const [externalLinkError, setExternalLinkError] = useState<string | null>(
    null,
  );

  const openOllamaSite = async () => {
    setExternalLinkError(null);
    try {
      await openUrl("https://ollama.com");
    } catch (error) {
      setExternalLinkError(workbenchErrorMessage(error));
    }
  };

  return (
    <section className="mt-3 space-y-3">
      {/* Steps needed to finish setup stay in view, not in a popover. */}
      <div>
        <h3 className="text-sm font-semibold text-ink">Server setup</h3>
        <p className="settings-row-description mt-1">
          Connect to an OpenAI-compatible server. With{" "}
          <a
            href="https://ollama.com"
            onClick={(e) => {
              e.preventDefault();
              void openOllamaSite();
            }}
            className="cursor-pointer underline hover:text-ink"
          >
            Ollama
          </a>{" "}
          installed, download a model with <code>ollama pull</code> and its
          name, then select it below. For LM Studio, llama.cpp, or vLLM, enter
          that server’s URL. Choose a model that uses tools, so it can open
          files and search.
        </p>
      </div>
      {externalLinkError && (
        <Notice tone="error" role="alert">
          <p>Couldn’t open ollama.com. {externalLinkError}</p>
        </Notice>
      )}
      <LocalServerUrl settings={settings} setSettings={setSettings} />
      <CredentialField
        label="Local API key"
        settingKey="local_api_key"
        value={settings.local_api_key}
        optional
        onSave={(value) => setSettings({ ...settings, local_api_key: value })}
      />
      <Field label="Model">
        <ModelPicker
          label="Local Model"
          value={settings.local_model}
          catalog={localCatalog}
          disabled={catalogBlocked.local}
          automaticLabel="Select a model…"
          onChange={(local_model) => setSettings({ ...settings, local_model })}
        />
        <CatalogStatus
          blocked={catalogBlocked.local}
          catalog={localCatalog}
          loading={catalogLoading.local}
          onRefresh={() => loadCatalog("local", settings, true)}
        />
      </Field>
      <Field
        label="Context size"
        help="How much text the model reads at once. Pipeline sets this for Ollama; a larger size needs more memory."
      >
        <SettingSelect
          label="Context size"
          value={settings.local_context_tokens ?? 0}
          options={contextSizes(settings.local_context_tokens ?? 0)}
          onChange={(local_context_tokens) =>
            setSettings({ ...settings, local_context_tokens })
          }
        />
      </Field>
    </section>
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
  // One reader drives the OpenAI card's pill and the account panel.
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
        <ProviderHeader name="Anthropic">{check("claude")}</ProviderHeader>
        <ProviderConnectionSettings
          provider="claude"
          settings={settings}
          setSettings={setSettings}
          dependencies={dependencies}
        />
        {settings.claude_access_mode === "api" ? (
          <CredentialField
            label="Claude API key"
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
                offered, choose “Create an API key.” Usage is billed to your
                Console account. Pipeline’s saved API key is only used by the
                direct API connection.
              </>
            ) : (
              <>
                Sign in through <code>claude auth login</code> and choose your
                Claude subscription. If that sign-in is unavailable, requests
                stop; Pipeline never switches to API billing. Your saved API key
                isn’t used in subscription mode.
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
        <ProviderHeader name="OpenAI">
          <ConnectionPill
            live
            state={chatgptConnectionState(
              chatgpt.status ?? undefined,
              chatgpt.pollError,
            )}
          />
        </ProviderHeader>
        <section
          id="workspace-provider"
          tabIndex={-1}
          className="settings-anchor settings-provider-scope"
        >
          <h3>ChatGPT account</h3>
          <ChatgptConnection account={chatgpt} />
        </section>
        <section className="settings-provider-scope">
          <div className="settings-provider-header">
            <h3>Reviews</h3>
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
              <details className="settings-disclosure">
                <summary>Advanced connection settings</summary>
                <div className="pt-4">
                  <Field
                    label="Reviews connection"
                    help="Use the older terminal connection only if reviews can’t start with the standard one."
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
                          label: "Standard (recommended)",
                        },
                        {
                          value: "legacy_cli",
                          label: "Terminal sign-in (older)",
                        },
                      ]}
                    />
                  </Field>
                  {settings.codex_backend === "legacy_cli" && (
                    <p className="settings-row-description mt-3">
                      This uses your terminal’s account. Run{" "}
                      <code>codex login</code> in a terminal to sign in. The
                      terminal sign-in can read files outside the review’s
                      selected folders, so use it only with documents you trust.
                    </p>
                  )}
                </div>
              </details>
              {settings.openai_api_key && (
                <p className="settings-row-description mt-3">
                  Your saved API key isn’t used in subscription mode.
                </p>
              )}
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
        <ProviderHeader name="Google">{check("antigravity")}</ProviderHeader>
        <p className="settings-row-description">
          Gemini uses the Google API key saved in Pipeline. API usage is billed
          separately.
        </p>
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
