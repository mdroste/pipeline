import type { Settings } from "./settingsTypes";
import type {
  ModelCatalog,
  ReviewModelChoice,
  RunModelOverrides,
} from "./reviewModelTypes";
import { settingsModels } from "./modelGrid";

export function defaultReviewModel(settings: Settings): ReviewModelChoice {
  const provider = settings.preferred_provider || "claude";
  return {
    provider,
    model:
      (provider === "local" ? settings.local_model : settings.default_model) ??
      "",
    effort: settings.default_effort ?? "",
  };
}

/** An extraction choice alone does not opt into a custom model arrangement. */
export function needsReviewTeam(value: RunModelOverrides | null): boolean {
  return (
    !value?.review &&
    !value?.agents.length &&
    value?.clear_settings_exceptions === undefined &&
    value?.override_workflow_pins === undefined
  );
}

/** New Review inherits combining from Primary; discard older draft overrides. */
export function withoutCombiningOverride(
  value: RunModelOverrides | null,
): RunModelOverrides | null {
  if (
    !value ||
    !(
      "merge_agent" in value ||
      "merge_model_overrides" in value ||
      "merge_effort_overrides" in value
    )
  )
    return value;
  const next = { ...value };
  delete next.merge_agent;
  delete next.merge_model_overrides;
  delete next.merge_effort_overrides;
  return next;
}

/** A review's starting models: the default model for everything, and any
 *  models Settings gives single stages. */
export function primaryReview(
  settings: Settings,
  value: RunModelOverrides | null,
  catalogs?: Record<string, ModelCatalog>,
): RunModelOverrides {
  const review = defaultReviewModel(settings);
  return {
    review,
    agents: [],
    model_overrides: {},
    effort_overrides: {},
    clear_settings_exceptions: true,
    override_workflow_pins: true,
    ...settingsModels(settings, review, catalogs),
    ...(value?.extraction_method
      ? { extraction_method: value.extraction_method }
      : {}),
    ...(value?.pangram ? { pangram: value.pangram } : {}),
  };
}
