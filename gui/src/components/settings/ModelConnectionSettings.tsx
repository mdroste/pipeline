import {
  API_BILLING,
  connectionAvailability,
  connectionDescription,
  connections,
  reviewConnectionId,
  type ConnectionId,
  type ProviderFamily,
} from "../../lib/connections";
import {
  connectionPresentation,
  missingConnectionState,
} from "../../lib/connectionStatus";
import { PROVIDER_LABELS, withAccessMode } from "../../lib/providers";
import Button from "../../ui/Button";
import Field from "../../ui/Field";
import Select from "../../ui/Select";
import type { DepsReport, Settings } from "../../lib/settingsTypes";
import { selectClass } from "./controls";
import { focusSettingsTarget } from "./navigation";

/** Each provider's card on Settings → Models. */
const PROVIDER_CARDS: Record<ProviderFamily, string> = {
  claude: "anthropic-provider",
  codex: "openai-provider",
  antigravity: "google-provider",
  local: "local-provider",
};

/** What choosing a connection costs, for those a label doesn't say it for. */
const PRESENTATION: Partial<Record<ConnectionId, string>> = {
  "claude-code-api": "API use is billed to your Console account.",
  "anthropic-api": API_BILLING,
  "openai-api": API_BILLING,
  "google-api": API_BILLING,
};

/** A provider's connection: a choice where it has several, and its cost. */
export function ModelConnectionField({
  settings,
  provider,
  onChange,
  dependencies,
  ariaLabel,
  showSetup = false,
}: {
  settings: Settings;
  provider: ProviderFamily;
  onChange: (connection: ConnectionId) => void;
  dependencies?: DepsReport | null;
  ariaLabel: string;
  showSetup?: boolean;
}) {
  const selected = reviewConnectionId(settings, provider);
  const description = PRESENTATION[selected];
  const choices = connections.filter(
    (connection) => connection.family === provider,
  );
  const missing = (connection: ConnectionId) =>
    dependencies !== undefined &&
    connectionAvailability(connection, settings, dependencies) === "missing";
  const needs = (connection: ConnectionId) =>
    connectionPresentation(
      missingConnectionState(connection, settings, dependencies),
    ).label;
  // The picker shows what a connection needs; one with no picker says it.
  return (
    <div className="min-w-0 text-ui-meta">
      {choices.length > 1 ? (
        <Field label="Connection" help={description}>
          {(field) => (
            <Select<ConnectionId>
              id={field.id}
              label={ariaLabel}
              describedBy={field.describedBy}
              className={selectClass}
              value={selected}
              onChange={onChange}
              options={choices.map((connection) => ({
                value: connection.id,
                label: `${connection.label}${
                  missing(connection.id) ? ` · ${needs(connection.id)}` : ""
                }`,
              }))}
            />
          )}
        </Field>
      ) : (
        <>
          <p className="settings-row-label">
            {connectionDescription(selected).label}
          </p>
          {(description || missing(selected)) && (
            <p className="settings-row-description mt-1">
              {description}
              {missing(selected) && (
                <span className="block text-warning">{needs(selected)}</span>
              )}
            </p>
          )}
        </>
      )}
      {showSetup && (
        <Button
          size="sm"
          variant="link"
          onClick={() => focusSettingsTarget(PROVIDER_CARDS[provider])}
        >
          Set up connection
        </Button>
      )}
    </div>
  );
}

/** The default owns its connection picker; other providers remain configurable. */
export function ProviderConnectionSettings({
  provider,
  settings,
  setSettings,
  dependencies,
}: {
  provider: "claude" | "codex";
  settings: Settings;
  setSettings: (settings: Settings) => void;
  dependencies?: DepsReport | null;
}) {
  const selected = reviewConnectionId(settings, provider);
  if (
    settings.default_model_chosen &&
    settings.preferred_provider === provider
  ) {
    return (
      <div className="flex flex-wrap items-center justify-between gap-2 text-ui-meta">
        <span>{connectionDescription(selected).label}</span>
        <Button
          size="sm"
          variant="link"
          onClick={() => focusSettingsTarget("Default connection")}
        >
          Change default connection
        </Button>
      </div>
    );
  }
  return (
    <ModelConnectionField
      provider={provider}
      settings={settings}
      dependencies={dependencies}
      ariaLabel={`${PROVIDER_LABELS[provider]} connection`}
      onChange={(id) =>
        setSettings(
          withAccessMode(settings, provider, connectionDescription(id).access),
        )
      }
    />
  );
}
