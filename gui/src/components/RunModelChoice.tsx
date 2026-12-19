import { useEffect, useState } from "react";
import type { DepsReport, Settings } from "../lib/settingsTypes";
import type { RunModelOverrides } from "../lib/reviewModelTypes";
import { withoutDefaultModel } from "../lib/modelChoice";
import { formatUsd } from "../lib/usageEstimate";
import { providerAvailability } from "../lib/connections";
import { providerTransport } from "../lib/providers";
import {
  changeReviewTeam,
  defaultReviewModel,
  hasSeparateParallelChoice,
  needsReviewTeam,
  primaryReview,
  withoutCombiningOverride,
  withoutProvider,
} from "../lib/reviewTeam";
import { Icon } from "../ui/icons";
import ReviewModelRows from "./review-setup/ReviewModelRows";
import ReviewRoster from "./review-setup/ReviewRoster";
import Tabs from "../ui/Tabs";
import Button from "../ui/Button";
import Checkbox from "../ui/Checkbox";
import Notice from "../ui/Notice";
import Spinner from "../ui/Spinner";
import { useReviewModelSetup } from "./review-setup/useReviewModelSetup";

interface Props {
  value: RunModelOverrides | null;
  disabled?: boolean;
  dependencies?: DepsReport | null;
  localLlmActive?: boolean;
  refreshKey?: number;
  onConnectModel?: () => void;
  onLimits?: () => void;
  onChange: (value: RunModelOverrides | null) => void;
  /** The Settings default model last copied into `value`, as JSON. */
  seed?: string | null;
  onSeed?: (seed: string | null) => void;
}

/** True while `value` is still the untouched copy of the default in `seed`. */
function followsSeed(value: RunModelOverrides | null, seed: string | null) {
  return (
    !!value &&
    seed !== null &&
    JSON.stringify(value.review) === seed &&
    !value.agents.length &&
    !Object.keys(value.model_overrides ?? {}).length &&
    !Object.keys(value.effort_overrides ?? {}).length &&
    value.clear_settings_exceptions === true &&
    value.override_workflow_pins === true
  );
}

/** Primary handles the whole review; extra models provide additional opinions. */
export default function RunModelChoice({
  value,
  disabled = false,
  dependencies,
  localLlmActive = false,
  refreshKey = 0,
  onConnectModel,
  onLimits,
  onChange,
  seed = null,
  onSeed,
}: Props) {
  const [tab, setTab] = useState<"models" | "per-step">("models");
  const {
    settings,
    config,
    catalogs,
    providers,
    catalogErrors,
    roster,
    loadError,
    rosterError,
    rosterLoading,
    retry,
  } = useReviewModelSetup(value, refreshKey, localLlmActive);
  // An empty choice becomes a copy of the Settings default. Until the user
  // edits it, that copy follows a new default saved in Settings.
  useEffect(() => {
    if (!settings || !config) return;
    const next = withoutCombiningOverride(value);
    const fresh = JSON.stringify(defaultReviewModel(settings));
    if (
      needsReviewTeam(next) ||
      (onSeed && followsSeed(next, seed) && seed !== fresh)
    ) {
      onSeed?.(fresh);
      onChange(primaryReview(settings, next));
    } else if (next !== value) onChange(next);
  }, [settings, config, value, seed, onChange, onSeed]);

  if (!settings || !config)
    return (
      <section
        aria-label="Model settings"
        className="review-setup-card review-model-card"
      >
        <h2>Review settings</h2>
        {loadError ? (
          <Notice
            tone="error"
            role="alert"
            action={
              <Button size="sm" onClick={retry}>
                Retry
              </Button>
            }
          >
            Couldn't load model choices. {loadError}
          </Notice>
        ) : (
          <Spinner label="Loading model choices…" />
        )}
      </section>
    );

  const selection = needsReviewTeam(value)
    ? primaryReview(settings, value)
    : withoutCombiningOverride(value)!;
  const defaultModel = defaultReviewModel(settings);
  const primary = selection.review ?? defaultModel;
  const primaryKey = `${primary.provider}:${providerTransport(settings, primary.provider)}`;
  const primaryModels = primary.model
    ? { [primaryKey]: { mode: "pinned" as const, model: primary.model } }
    : {};
  const primaryEfforts = primary.effort ? { [primaryKey]: primary.effort } : {};
  const runSettings: Settings = {
    ...settings,
    preferred_provider: primary.provider,
    default_model: primary.provider === "local" ? "" : primary.model,
    default_effort: primary.effort,
    local_model:
      primary.provider === "local" && primary.model
        ? primary.model
        : settings.local_model,
  };
  const noModelsConnected = providers.every(
    (provider) =>
      providerAvailability(provider, settings, dependencies) === "missing",
  );
  const separateParallel = hasSeparateParallelChoice(selection, settings);
  // Pipeline checks make no model call, and an editorial (Declaude) stage keeps
  // one editor each, so neither can take added models.
  const canAddReviewers = config.steps.some(
    (step) =>
      step.enabled &&
      step.phase === "parallel" &&
      step.kind !== "analyzer" &&
      typeof step.output_schema?.["x-pipeline-editorial-stage"] !== "string",
  );
  const team = separateParallel
    ? [primary.provider]
    : selection.agents.length
      ? selection.agents
      : [primary.provider];
  const hasExceptions =
    !selection.clear_settings_exceptions ||
    !selection.override_workflow_pins ||
    separateParallel;
  const changed =
    primary.provider !== defaultModel.provider ||
    primary.model !== defaultModel.model ||
    primary.effort !== defaultModel.effort ||
    !!selection.agents.length ||
    hasExceptions;
  const change = (patch: Partial<RunModelOverrides>) =>
    onChange({ ...selection, review: primary, ...patch });
  const common = {
    settings: withoutDefaultModel(settings),
    catalogs,
    providers,
    dependencies,
    disabled,
  };
  const limits = [
    settings.review_max_cost_usd
      ? formatUsd(settings.review_max_cost_usd)
      : null,
    settings.review_max_calls ? settings.review_max_calls + " calls" : null,
    settings.review_max_minutes
      ? settings.review_max_minutes + " minutes"
      : null,
  ].filter(Boolean);
  const tabs = [
    { value: "models" as const, label: "Models" },
    ...(!noModelsConnected
      ? [{ value: "per-step" as const, label: "Per-step models" }]
      : []),
  ];
  const activeTab = tabs.some((item) => item.value === tab) ? tab : "models";

  return (
    <section
      aria-label="Model settings"
      className="review-setup-card review-model-card"
    >
      <div className="review-section-heading">
        <h2>Review settings</h2>
        {changed && !noModelsConnected && (
          <Button
            size="sm"
            variant="quiet"
            disabled={disabled}
            onClick={() => onChange(primaryReview(settings, selection))}
          >
            Reset
          </Button>
        )}
      </div>
      <Tabs
        label="Review options"
        tabs={tabs}
        value={activeTab}
        onChange={setTab}
        className="review-inspector-tabs"
        panelClassName="review-inspector-body"
      >
        {!noModelsConnected && catalogErrors.length > 0 && (
          <Notice
            tone="error"
            role="alert"
            action={
              <Button size="sm" onClick={retry}>
                Retry
              </Button>
            }
          >
            Couldn't load model lists for {catalogErrors.join(", ")}. Saved
            choices are kept.
          </Notice>
        )}
        {!noModelsConnected && rosterError && (
          <Notice
            tone="error"
            role="alert"
            action={
              <Button size="sm" onClick={retry}>
                Retry
              </Button>
            }
          >
            Couldn't check models for each step. {rosterError}
          </Notice>
        )}
        {activeTab === "models" && noModelsConnected && (
          <div role="alert" className="review-model-empty">
            <p>No models connected.</p>
            {onConnectModel ? (
              <Button disabled={disabled} onClick={onConnectModel}>
                Connect a model
                <Icon name="arrow" className="h-3.5 w-3.5" />
              </Button>
            ) : (
              <span>Connect a model in Settings to start a review.</span>
            )}
          </div>
        )}
        {activeTab === "models" && !noModelsConnected && (
          <>
            <ReviewModelRows
              {...common}
              label="Review models"
              team
              multi={canAddReviewers && !separateParallel}
              agents={team}
              modelOverrides={{
                ...withoutProvider(
                  separateParallel ? {} : selection.model_overrides,
                  primary.provider,
                ),
                ...primaryModels,
              }}
              effortOverrides={{
                ...withoutProvider(
                  separateParallel ? {} : selection.effort_overrides,
                  primary.provider,
                ),
                ...primaryEfforts,
              }}
              onChange={(next) => {
                const updated = changeReviewTeam(selection, next, settings);
                onChange(
                  separateParallel
                    ? { ...selection, review: updated.review }
                    : updated,
                );
              }}
            />
            {canAddReviewers && !separateParallel && (
              <p className="review-team-help">
                Each added model reviews the paper independently; the first
                model combines their comments.
              </p>
            )}
            {hasExceptions && (
              <button
                type="button"
                className="review-inspect-exceptions"
                onClick={() => setTab("per-step")}
              >
                Some steps use their own models · Per-step models
              </button>
            )}
          </>
        )}
        {activeTab === "per-step" && (
          <>
            <div className="review-inheritance">
              <Checkbox
                label="Keep model choices from Settings"
                checked={!selection.clear_settings_exceptions}
                disabled={disabled}
                onChange={(checked) =>
                  change({ clear_settings_exceptions: !checked })
                }
              />
              <Checkbox
                label="Keep models chosen by this design"
                checked={!selection.override_workflow_pins}
                disabled={disabled}
                onChange={(checked) =>
                  change({ override_workflow_pins: !checked })
                }
              />
            </div>
            {separateParallel && (
              <div className="review-custom-parallel">
                <div className="review-section-heading">
                  <h3>Models for independent reviewers</h3>
                  <Button
                    size="sm"
                    variant="quiet"
                    disabled={disabled}
                    onClick={() =>
                      change({
                        agents: [],
                        model_overrides: {},
                        effort_overrides: {},
                      })
                    }
                  >
                    Use the first model
                  </Button>
                </div>
                <ReviewModelRows
                  {...common}
                  settings={runSettings}
                  label="Independent reviewer models"
                  multi
                  agents={selection.agents}
                  modelOverrides={selection.model_overrides}
                  effortOverrides={selection.effort_overrides}
                  onChange={(next) =>
                    change({
                      agents: next.agents,
                      model_overrides: next.modelOverrides,
                      effort_overrides: next.effortOverrides,
                    })
                  }
                />
              </div>
            )}
            {rosterLoading ? (
              <Spinner inline label="Checking models for each step…" />
            ) : (
              roster && (
                <ReviewRoster
                  roster={roster}
                  settings={runSettings}
                  catalogs={catalogs}
                  pageSize={separateParallel ? 1 : 2}
                />
              )
            )}
          </>
        )}
      </Tabs>
      {onLimits && (
        <div className="review-limits">
          <h3>Review limits</h3>
          <p>{limits.join(" · ") || "No default limits set"}</p>
          <Button
            size="sm"
            variant="link"
            disabled={disabled}
            onClick={onLimits}
          >
            Edit defaults for all reviews
          </Button>
        </div>
      )}
    </section>
  );
}
