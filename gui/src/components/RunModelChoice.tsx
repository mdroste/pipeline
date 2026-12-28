import { useEffect, useRef, useState } from "react";
import type { DepsReport, Settings } from "../lib/settingsTypes";
import type { ModelCatalog, RunModelOverrides } from "../lib/reviewModelTypes";
import {
  adoptWorkflowModels,
  COMBINE,
  fitWorkflow,
  gridStages,
  modelsFor,
  sameModels,
  workflowModelSteps,
} from "../lib/modelGrid";
import { callsModel } from "../lib/callsModel";
import { formatUsd } from "../lib/usageEstimate";
import { providerAvailability } from "../lib/connections";
import {
  needsReviewTeam,
  primaryReview,
  withoutCombiningOverride,
} from "../lib/reviewTeam";
import { followsSeed } from "../lib/reviewDraft";
import { workbenchErrorMessage } from "../lib/workbenchError";
import { Icon } from "../ui/icons";
import ReviewModels from "./review-setup/ReviewModels";
import {
  columnAliases,
  modelColumns,
  type ColumnAliases,
} from "./review-setup/modelColumns";
import ReviewSettingsRow from "./review-setup/ReviewSettingsRow";
import { useReviewSetupEnvironment } from "./reviewSetupEnvironment";
import Button from "../ui/Button";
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
  /** The starting models last copied from Settings into `value`, as JSON. */
  seed?: string | null;
  onSeed?: (seed: string | null) => void;
  /** Focuses the model control each time this changes. */
  focusModelsKey?: number;
  /** Reuse the grid's duplicate names in the prepared plan summary. */
  onColumnAliases?: (aliases: ColumnAliases) => void;
}

/** The starting models for `settings`, as the seed compares them. */
const startingSeed = (
  settings: Settings,
  catalogs: Record<string, ModelCatalog>,
) => JSON.stringify(primaryReview(settings, null, catalogs));

/** New review's Settings card: the review's models and the
 *  limits. The models start as a copy of the ones in Settings. */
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
  focusModelsKey = 0,
  onColumnAliases,
}: Props) {
  const [limitsOpen, setLimitsOpen] = useState(false);
  const card = useRef<HTMLElement>(null);
  const environment = useReviewSetupEnvironment();
  const {
    settings,
    config,
    catalogs,
    catalogsLoading,
    providers,
    catalogErrors,
    roster,
    loadError,
    rosterError,
    retry,
  } = useReviewModelSetup(value, refreshKey, localLlmActive);
  // An empty choice becomes a copy of the models in Settings. Until the user
  // edits it, that copy follows what Settings saves, and it is copied again
  // when the model lists say what each model offers. A choice for a step goes
  // when the workflow no longer has that step.
  useEffect(() => {
    if (!settings || !config) return;
    const next = withoutCombiningOverride(value);
    const fresh = startingSeed(settings, catalogs);
    if (
      needsReviewTeam(next) ||
      (onSeed && !catalogsLoading && followsSeed(next, seed) && seed !== fresh)
    ) {
      onSeed?.(fresh);
      onChange(primaryReview(settings, next, catalogs));
      return;
    }
    const fitted = fitWorkflow(next!, gridStages(config, next!));
    if (fitted !== value) onChange(fitted);
  }, [
    settings,
    config,
    catalogs,
    catalogsLoading,
    value,
    seed,
    onChange,
    onSeed,
  ]);
  // A workflow of Pipeline checks has no model to choose or connect.
  const modelFree = !!config && !callsModel(config);
  const noModelsConnected =
    !modelFree &&
    !!settings &&
    providers.every(
      (provider) =>
        providerAvailability(provider, settings, dependencies) === "missing",
    );
  useEffect(() => {
    if (!onColumnAliases) return;
    onColumnAliases(
      settings &&
        config &&
        value?.added_models?.length &&
        !modelFree &&
        !noModelsConnected
        ? columnAliases(
            value,
            gridStages(config, value),
            modelColumns(value, settings, catalogs),
          )
        : null,
    );
  }, [
    settings,
    config,
    catalogs,
    value,
    modelFree,
    noModelsConnected,
    onColumnAliases,
  ]);
  // A request to show the models focuses their control once it exists.
  const pendingFocus = useRef(false);
  useEffect(() => {
    if (focusModelsKey) pendingFocus.current = true;
  }, [focusModelsKey]);
  useEffect(() => {
    const control = card.current?.querySelector<HTMLElement>(
      '[data-model-column="0"], .review-model-empty button',
    );
    if (pendingFocus.current && control) {
      pendingFocus.current = false;
      control.focus();
    }
  });
  // The workflow whose own models this review has taken over.
  const [adopted, setAdopted] = useState<unknown>(null);
  const [adopting, setAdopting] = useState(false);
  const [adoptError, setAdoptError] = useState<string | null>(null);

  if (!settings || !config)
    return (
      <section
        id="review-models"
        tabIndex={-1}
        aria-label="Settings"
        className="review-setup-card review-settings-card"
      >
        <h2>Settings</h2>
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

  const starting = primaryReview(settings, value, catalogs);
  const selection = needsReviewTeam(value)
    ? starting
    : withoutCombiningOverride(value)!;
  const stages = gridStages(config, selection);
  const changed = !sameModels(selection, starting);

  // A workflow can name models for its steps. They apply only when asked for.
  const ownSteps = workflowModelSteps(config);
  const usesOwn = stages.some((stage) =>
    stage.steps.some(
      (step) =>
        ownSteps.includes(step.id) &&
        !step.idle &&
        modelsFor(selection, stage, step).some((column) => column > 0),
    ),
  );
  const offerOwn = ownSteps.length > 0 && !usesOwn && adopted !== config;
  const adopt = async () => {
    setAdopting(true);
    setAdoptError(null);
    try {
      const entries = await environment.modelRoster({
        runParallelOverrides: {
          ...starting,
          review: selection.review,
          added_models: undefined,
          stage_models: undefined,
          step_models: undefined,
          override_workflow_pins: false,
        },
      });
      onChange(adoptWorkflowModels(selection, config, entries, catalogs));
      setAdopted(config);
    } catch (error) {
      setAdoptError(workbenchErrorMessage(error));
    } finally {
      setAdopting(false);
    }
  };
  const steps = ownSteps.filter((id) => id !== COMBINE).length;
  const own = offerOwn && (
    <div className="review-own-models">
      <p>
        This workflow sets its own{" "}
        {steps === 0
          ? "model for combining comments"
          : steps === 1
            ? "model for 1 step"
            : `models for ${steps} steps`}
        .
      </p>
      <Button
        size="sm"
        disabled={disabled || adopting}
        onClick={() => void adopt()}
      >
        {steps > 1 ? "Use them" : "Use it"}
      </Button>
      {adoptError && (
        <p role="alert" className="text-danger">
          Couldn't read the workflow's models. {adoptError}
        </p>
      )}
    </div>
  );
  const limits = [
    settings.review_max_cost_usd
      ? formatUsd(settings.review_max_cost_usd)
      : null,
    settings.review_max_calls ? settings.review_max_calls + " calls" : null,
    settings.review_max_minutes
      ? settings.review_max_minutes + " minutes"
      : null,
  ].filter(Boolean);
  const limitRows: [string, string | null][] = [
    [
      "Cost",
      settings.review_max_cost_usd
        ? formatUsd(settings.review_max_cost_usd)
        : null,
    ],
    [
      "Model calls",
      settings.review_max_calls ? String(settings.review_max_calls) : null,
    ],
    [
      "Minutes",
      settings.review_max_minutes ? String(settings.review_max_minutes) : null,
    ],
  ];

  return (
    <section
      ref={card}
      id="review-models"
      tabIndex={-1}
      aria-label="Settings"
      className="review-setup-card review-settings-card"
    >
      <div className="review-section-heading">
        <h2>Settings</h2>
        {changed && !noModelsConnected && !modelFree && (
          <Button
            size="sm"
            variant="quiet"
            disabled={disabled}
            onClick={() => {
              setAdopted(null);
              onChange(starting);
            }}
          >
            Reset
          </Button>
        )}
      </div>
      {!noModelsConnected && !modelFree && catalogErrors.length > 0 && (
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
      {!noModelsConnected && !modelFree && rosterError && (
        <Notice
          tone="error"
          role="alert"
          action={
            <Button size="sm" onClick={retry}>
              Retry
            </Button>
          }
        >
          Couldn't check this review's models. {rosterError}
        </Notice>
      )}
      <div className="review-settings-rows">
        {modelFree ? null : noModelsConnected ? (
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
        ) : (
          <ReviewModels
            value={selection}
            stages={stages}
            source={{ settings, catalogs, providers, dependencies }}
            roster={roster}
            disabled={disabled}
            notice={own || undefined}
            onChange={onChange}
          />
        )}
        {onLimits && (
          <ReviewSettingsRow
            id="review-settings-limits"
            label="Limits"
            value={limits.join(" · ") || "No limits"}
            open={limitsOpen}
            onToggle={() => setLimitsOpen(!limitsOpen)}
          >
            <dl className="review-limit-facts">
              {limitRows.map(([name, amount]) => (
                <div key={name}>
                  <dt>{name}</dt>
                  <dd>{amount ?? "No limit"}</dd>
                </div>
              ))}
            </dl>
            <p className="review-limits-note">
              These apply to every review.{" "}
              <Button
                size="sm"
                variant="link"
                disabled={disabled}
                onClick={onLimits}
              >
                Change in Settings
              </Button>
            </p>
          </ReviewSettingsRow>
        )}
      </div>
    </section>
  );
}
