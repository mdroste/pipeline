import { useEffect, useRef, useState } from "react";
import type { DepsReport, Settings } from "../lib/settingsTypes";
import type { ModelCatalog, RunModelOverrides } from "../lib/reviewModelTypes";
import {
  adoptWorkflowModels,
  COMBINE,
  fitWorkflow,
  gridModels,
  gridStages,
  modelsFor,
  sameModels,
  workflowModelSteps,
} from "../lib/modelGrid";
import { callsModel } from "../lib/callsModel";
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
import { useReviewSetupEnvironment } from "./reviewSetupEnvironment";
import Button from "../ui/Button";
import Card from "../ui/Card";
import EmptyState from "../ui/EmptyState";
import Notice from "../ui/Notice";
import SectionHeading from "../ui/SectionHeading";
import Spinner from "../ui/Spinner";
import Well from "../ui/Well";
import { useReviewModelSetup } from "./review-setup/useReviewModelSetup";

interface Props {
  value: RunModelOverrides | null;
  disabled?: boolean;
  dependencies?: DepsReport | null;
  localLlmActive?: boolean;
  refreshKey?: number;
  onConnectModel?: () => void;
  onChange: (value: RunModelOverrides | null) => void;
  /** The starting models last copied from Settings into `value`, as JSON. */
  seed?: string | null;
  onSeed?: (seed: string | null) => void;
  /** Focuses the model control each time this changes. */
  focusModelsKey?: number;
}

/** The starting models for `settings`, as the seed compares them. */
const startingSeed = (
  settings: Settings,
  catalogs: Record<string, ModelCatalog>,
) => JSON.stringify(primaryReview(settings, null, catalogs));

/** New review's Model card. The models start as a copy of the ones in
 *  Settings. A workflow that calls no model has no card. */
export default function RunModelChoice({
  value,
  disabled = false,
  dependencies,
  localLlmActive = false,
  refreshKey = 0,
  onConnectModel,
  onChange,
  seed = null,
  onSeed,
  focusModelsKey = 0,
}: Props) {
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
  // A request to show the models focuses their control once it exists.
  const pendingFocus = useRef(false);
  useEffect(() => {
    if (focusModelsKey) pendingFocus.current = true;
  }, [focusModelsKey]);
  useEffect(() => {
    const control = card.current?.querySelector<HTMLElement>(
      '[data-model-column="0"], [data-connect-model] button',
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
      <Card id="review-models" tabIndex={-1} title="Model">
        {loadError ? (
          <Notice
            variant="inline"
            tone="error"
            role="alert"
            action={
              <Button size="sm" onClick={retry}>
                Retry
              </Button>
            }
          >
            Couldn’t load model choices. {loadError}
          </Notice>
        ) : (
          <Spinner label="Loading model choices…" />
        )}
      </Card>
    );

  if (modelFree) return null;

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
    <Well className="my-2 flex flex-wrap items-center gap-x-3 gap-y-2 py-2 text-ui-label">
      <p className="flex-[1_1_12rem]">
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
        <Notice variant="inline" tone="error" role="alert">
          Couldn’t read the workflow’s models. {adoptError}
        </Notice>
      )}
    </Well>
  );
  const title = gridModels(selection).length > 1 ? "Models" : "Model";
  const heading = (
    <SectionHeading
      level={2}
      className="review-model-heading"
      action={
        // Always given, so the heading keeps its line when Reset appears.
        <>
          {changed && !noModelsConnected && (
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
        </>
      }
    >
      {title}
    </SectionHeading>
  );
  const problems = [
    catalogErrors.length > 0 &&
      `Couldn’t load model lists for ${catalogErrors.join(", ")}. Saved choices are kept.`,
    rosterError && `Couldn’t check this review’s models. ${rosterError}`,
  ].filter((problem) => typeof problem === "string");

  return (
    <Card ref={card} id="review-models" tabIndex={-1} aria-label={title}>
      {noModelsConnected ? (
        <>
          {heading}
          <div role="alert" data-connect-model="">
            <EmptyState
              title="No models connected."
              description={
                onConnectModel
                  ? undefined
                  : "Connect a model in Settings to start a review."
              }
              action={
                onConnectModel && (
                  <Button disabled={disabled} onClick={onConnectModel}>
                    Connect a model
                    <Icon size="sm" name="arrow" />
                  </Button>
                )
              }
            />
          </div>
        </>
      ) : (
        <ReviewModels
          heading={heading}
          value={selection}
          stages={stages}
          source={{ settings, catalogs, providers, dependencies }}
          roster={roster}
          disabled={disabled}
          notice={
            <>
              {problems.map((problem) => (
                <Notice
                  key={problem}
                  className="my-2"
                  variant="inline"
                  tone="error"
                  role="alert"
                  action={
                    <Button size="sm" onClick={retry}>
                      Retry
                    </Button>
                  }
                >
                  {problem}
                </Notice>
              ))}
              {own}
            </>
          }
          onChange={onChange}
        />
      )}
    </Card>
  );
}
