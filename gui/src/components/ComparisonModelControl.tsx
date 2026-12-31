import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { settingsClient } from "../lib/settingsClient";
import type { Settings } from "../lib/settingsTypes";
import type { ModelCatalog, ReviewModelChoice } from "../lib/reviewModelTypes";
import { unsetModel, withoutDefaultModel } from "../lib/modelChoice";
import {
  API_BILLING,
  connectionAvailability,
  connectionDescription,
  connections,
  reviewConnectionId,
  type ConnectionId,
} from "../lib/connections";
import {
  connectionPresentation,
  missingConnectionState,
} from "../lib/connectionStatus";
import {
  PROVIDERS,
  withDefaultConnection,
  type Provider,
} from "../lib/providers";
import { fitThinking } from "../lib/reviewThinking";
import { workbenchErrorMessage } from "../lib/workbenchError";
import Button from "../ui/Button";
import Field from "../ui/Field";
import Notice from "../ui/Notice";
import Select from "../ui/Select";
import ReviewModelPicker from "./review-setup/ReviewModelPicker";

export interface ComparisonModel {
  provider: string;
  model: string;
  effort: string;
  accessMode: string;
}

/** The settings, and the model list of each connection a comparison can use.
 *  A list belongs to a connection, not to a provider: a plan and an API key
 *  offer different models. */
function useComparisonModels() {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [error, setError] = useState("");
  const [lists, setLists] = useState<Record<string, ModelCatalog>>({});
  const [failed, setFailed] = useState<Record<string, string>>({});
  const [attempt, setAttempt] = useState(0);
  const requested = useRef(new Set<ConnectionId>());
  const load = useCallback(
    (from: Settings, provider: string, refresh: boolean) => {
      const id = reviewConnectionId(from, provider);
      requested.current.add(id);
      void settingsClient
        .modelCatalog({ provider, settings: from, refresh })
        .then(
          (catalog) => setLists((now) => ({ ...now, [id]: catalog })),
          (cause) =>
            setFailed((now) => ({
              ...now,
              [id]: workbenchErrorMessage(cause),
            })),
        );
    },
    [],
  );
  useEffect(() => {
    let live = true;
    setError("");
    void settingsClient
      .load()
      .then((value) => {
        if (!value?.settings) throw new Error("Settings unavailable");
        if (live) setSettings(value.settings);
      })
      .catch((cause) => {
        if (live) setError(workbenchErrorMessage(cause));
      });
    return () => {
      live = false;
    };
  }, [attempt]);
  const providers = useMemo(
    () =>
      settings
        ? (PROVIDERS as readonly Provider[]).filter(
            (provider) => provider !== "local" || settings.local_model?.trim(),
          )
        : [],
    [settings],
  );
  useEffect(() => {
    if (!settings) return;
    for (const provider of [settings.preferred_provider, ...providers])
      if (!requested.current.has(reviewConnectionId(settings, provider)))
        load(settings, provider, false);
  }, [settings, providers, load]);
  const catalogs = useMemo(
    () =>
      Object.fromEntries(
        PROVIDERS.flatMap((provider) => {
          const list =
            settings && lists[reviewConnectionId(settings, provider)];
          return list ? [[provider, list]] : [];
        }),
      ) as Record<string, ModelCatalog>,
    [settings, lists],
  );
  return {
    settings,
    error,
    providers,
    catalogs,
    failed,
    /** Uses another connection here. Settings keeps its own. */
    connect: (id: ConnectionId) => {
      if (settings) setSettings(withDefaultConnection(settings, id));
    },
    /** Checks one provider's connection again, or loads the settings. */
    retry: (provider?: string) => {
      if (!settings || !provider) {
        setAttempt((count) => count + 1);
        return;
      }
      const id = reviewConnectionId(settings, provider);
      const without = <T,>(all: Record<string, T>): Record<string, T> =>
        Object.fromEntries(Object.entries(all).filter(([key]) => key !== id));
      setLists(without);
      setFailed(without);
      load(settings, provider, true);
    },
  };
}

/** What a connection that isn't set up needs. */
const needs = (id: ConnectionId, settings: Settings) =>
  connectionPresentation(missingConnectionState(id, settings, null)).label;

/** The model that compares two reviews: the default one until another is chosen
 *  here, for this comparison only. */
export default function ComparisonModelControl({
  onChange,
  disabled = false,
}: {
  onChange: (choice: ComparisonModel | null) => void;
  disabled?: boolean;
}) {
  const { settings, error, providers, catalogs, failed, connect, retry } =
    useComparisonModels();
  const [chosen, setChosen] = useState<ReviewModelChoice | null>(null);
  const choice = useMemo<ReviewModelChoice | null>(
    () =>
      chosen ??
      (settings && {
        provider: settings.preferred_provider,
        model:
          settings.preferred_provider === "local"
            ? (settings.local_model ?? "")
            : (settings.default_model ?? ""),
        effort: settings.default_effort || "",
      }),
    [chosen, settings],
  );
  const connection =
    settings && choice
      ? connectionDescription(reviewConnectionId(settings, choice.provider))
      : null;
  const catalog = choice ? catalogs[choice.provider] : undefined;
  const failure = error || (connection ? failed[connection.id] : "");
  const resolved =
    (settings &&
      choice &&
      (choice.model ||
        unsetModel(withoutDefaultModel(settings), choice.provider, catalog)
          .id)) ||
    "";
  const connectionError =
    catalog?.warning ||
    (catalog?.stale
      ? "Model availability needs a fresh connection check."
      : "");
  const reason = failure
    ? "Couldn’t load comparison models."
    : !settings || !connection || !catalog
      ? "Loading comparison models…"
      : connectionError
        ? "Couldn’t verify the comparison connection."
        : connectionAvailability(connection.id, settings, null) === "missing"
          ? "Connect this model in Settings to compare."
          : !catalog.models.some(
                (item) => item.id === resolved && !item.deprecated,
              )
            ? "Choose an available model to compare."
            : "";
  const problem = failure || connectionError;
  const { provider, effort } = choice ?? { provider: "", effort: "" };
  const access = connection?.access ?? "";
  useEffect(() => {
    onChange(
      reason ? null : { provider, model: resolved, effort, accessMode: access },
    );
  }, [provider, resolved, effort, access, reason, onChange]);
  return (
    <div className="grid min-w-0 gap-2">
      {settings && choice && connection && (
        <>
          <div className="grid gap-1">
            <span className="ui-field-label">Compare with</span>
            <ReviewModelPicker
              label="Compare with"
              value={choice}
              source={{ settings, catalogs, providers, dependencies: null }}
              disabled={disabled}
              onChange={(next) =>
                setChosen(fitThinking(next, null, catalogs[next.provider]))
              }
            />
          </div>
          <Field label="Connection">
            {(field) => (
              <Select<ConnectionId>
                id={field.id}
                labelledBy={field.labelId}
                value={connection.id}
                disabled={disabled}
                onChange={(id) => {
                  connect(id);
                  setChosen({
                    provider: connectionDescription(id).family,
                    model: "",
                    effort: "",
                  });
                }}
                options={connections.map(({ id, label }) => ({
                  value: id,
                  label:
                    connectionAvailability(id, settings, null) === "missing"
                      ? `${label} · ${needs(id, settings)}`
                      : label,
                }))}
              />
            )}
          </Field>
        </>
      )}
      {reason && (
        <Notice
          variant="inline"
          tone={problem ? "error" : "info"}
          role={problem ? "alert" : "status"}
          action={
            problem && (
              <Button
                variant="link"
                size="sm"
                onClick={() => retry(settings ? provider : undefined)}
              >
                Retry
              </Button>
            )
          }
        >
          {[reason, connectionError].filter(Boolean).join(" ")}
        </Notice>
      )}
      <p className="text-ui-meta text-ink-muted">
        Sends both reports and saved model outputs. Uses one additional model
        call.{access && access !== "subscription" && ` ${API_BILLING}`}
      </p>
    </div>
  );
}
