import { useEffect, useState } from "react";
import { settingsClient } from "../lib/settingsClient";
import type { Settings } from "../lib/settingsTypes";
import type { ModelCatalog } from "../lib/reviewModelTypes";
import { unsetModel, modelDisplayName } from "../lib/modelChoice";
import {
  connectionDescription,
  reviewConnectionId,
  connectionAvailability,
} from "../lib/connections";
import DefaultModelSettings from "./settings/DefaultModelSettings";
import Button from "../ui/Button";
import { workbenchErrorMessage } from "../lib/workbenchError";
export interface ComparisonModel {
  provider: string;
  model: string;
  effort: string;
  accessMode: string;
}
export default function ComparisonModelControl({
  onChange,
  disabled = false,
}: {
  onChange: (choice: ComparisonModel | null) => void;
  disabled?: boolean;
}) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [catalog, setCatalog] = useState<ModelCatalog | null>(null);
  const [error, setError] = useState("");
  const [attempt, setAttempt] = useState(0);
  const [loading, setLoading] = useState(true);
  useEffect(() => {
    if (settings) return;
    let live = true;
    setLoading(true);
    setError("");
    void settingsClient
      .load()
      .then((value) => {
        if (!value?.settings) throw new Error("Settings unavailable");
        if (live) setSettings(value.settings);
      })
      .catch((cause) => {
        if (live) {
          setError(workbenchErrorMessage(cause));
          setLoading(false);
        }
      });
    return () => {
      live = false;
    };
  }, [attempt]);
  const provider = settings?.preferred_provider;
  const access = settings
    ? connectionDescription(
        reviewConnectionId(settings, settings.preferred_provider),
      ).access
    : "";
  useEffect(() => {
    if (!settings) return;
    let live = true;
    setLoading(true);
    setCatalog(null);
    setError("");
    void settingsClient
      .modelCatalog({
        provider: settings.preferred_provider,
        settings,
        refresh: attempt > 0,
      })
      .then(
        (value) => {
          if (live) setCatalog(value);
        },
        (cause) => {
          if (live) setError(workbenchErrorMessage(cause));
        },
      )
      .finally(() => {
        if (live) setLoading(false);
      });
    return () => {
      live = false;
    };
  }, [provider, access, attempt]);
  const resolved = settings
    ? (settings.preferred_provider === "local"
        ? settings.local_model
        : settings.default_model) ||
      unsetModel(settings, settings.preferred_provider, catalog ?? undefined)
        .id ||
      ""
    : "";
  const missing =
    settings &&
    connectionAvailability(
      reviewConnectionId(settings, settings.preferred_provider),
      settings,
      null,
    ) === "missing";
  const connectionError =
    catalog?.warning ||
    (catalog?.stale
      ? "Model availability needs a fresh connection check."
      : "");
  const reason = loading
    ? "Loading comparison models…"
    : error
      ? "Couldn't load comparison models."
      : connectionError
        ? "Couldn't verify the comparison connection."
        : missing
          ? "Connect this model in Settings to compare."
          : !resolved ||
              !catalog?.models.some(
                (item) => item.id === resolved && !item.deprecated,
              )
            ? "Choose an available model to compare."
            : "";
  useEffect(() => {
    onChange(
      !settings || reason
        ? null
        : {
            provider: settings.preferred_provider,
            model: resolved,
            effort: settings.default_effort || "",
            accessMode: access,
          },
    );
  }, [settings, resolved, reason, access, onChange]);
  return (
    <div className="min-w-0 text-ui-label">
      <details>
        <summary className="cursor-pointer">
          Compare with{" "}
          {settings
            ? connectionDescription(
                reviewConnectionId(settings, settings.preferred_provider),
              ).label
            : "…"}
          {resolved
            ? ` · ${modelDisplayName(catalog ?? undefined, resolved)}`
            : ""}
        </summary>
        <div className="mt-2 max-w-2xl rounded border border-line p-3">
          <fieldset disabled={disabled}>
            {settings && (
              <DefaultModelSettings
                comparison
                settings={{ ...settings, default_model_chosen: true }}
                setSettings={(value) => {
                  if (!disabled) setSettings(value);
                }}
                catalogs={catalog ? { [catalog.provider]: catalog } : {}}
                catalogBlocked={{}}
              />
            )}
          </fieldset>
          <p className="mt-2 text-ui-meta text-ink-muted">
            Applies only to this comparison.
          </p>
        </div>
      </details>
      {reason && (
        <p
          role={error || connectionError ? "alert" : "status"}
          className="mt-1 text-ui-meta text-ink-muted"
        >
          {reason}
          {connectionError && <span className="ml-1">{connectionError}</span>}
          {(error || connectionError) && (
            <Button
              variant="link"
              size="sm"
              className="ml-2"
              onClick={() => setAttempt((v) => v + 1)}
            >
              Retry
            </Button>
          )}
        </p>
      )}
      <p className="mt-1 text-ui-meta text-ink-muted">
        Sends both reports and saved model outputs. Uses one additional model
        call. API charges may apply.
      </p>
    </div>
  );
}
