// Column labels are presentation only. Assignments stay indexed by position,
// including two otherwise identical models that handle different steps.
import {
  connectionDescription,
  reviewConnectionId,
} from "../../lib/connections";
import { reviewModelText } from "../../lib/modelChoice";
import {
  gridModels,
  modelsFor,
  shownStages,
  COMBINE,
  SPECIALISTS,
  type GridStage,
} from "../../lib/modelGrid";
import type {
  ModelCatalog,
  RosterEntry,
  RunModelOverrides,
} from "../../lib/reviewModelTypes";
import type { Settings } from "../../lib/settingsTypes";

export function modelColumns(
  value: RunModelOverrides,
  settings: Settings,
  catalogs: Record<string, ModelCatalog>,
) {
  const choices = gridModels(value).map((choice) => ({
    ...choice,
    ...reviewModelText(settings, choice, catalogs),
  }));
  return choices.map((choice, index) => {
    const sameName = choices.filter((other) => other.name === choice.name);
    const sameConnection = sameName.filter(
      (other) => other.provider === choice.provider,
    );
    const sameEffort = sameConnection.filter(
      (other) => other.effort === choice.effort,
    );
    const detail =
      sameName.length === 1
        ? ""
        : [
            sameConnection.length < sameName.length &&
              connectionDescription(
                reviewConnectionId(settings, choice.provider),
              ).label,
            choice.thinking ||
              (sameEffort.length < sameConnection.length && "Default thinking"),
            sameEffort.length > 1 && `Model ${index + 1}`,
          ]
            .filter(Boolean)
            .join(" · ");
    return {
      ...choice,
      detail,
      label: detail ? `${choice.name} · ${detail}` : choice.name,
    };
  });
}

/** Match the prepared plan by step as well as model. Adjacent calls on the
 *  same model can share a roster entry even if their grid columns differ. */
export function columnAliases(
  value: RunModelOverrides,
  stages: GridStage[],
  columns: ReturnType<typeof modelColumns>,
) {
  const aliases = columns.flatMap((column, index) => {
    if (!column.detail) return [];
    const steps = shownStages(stages).flatMap((stage) =>
      stage.steps
        .filter((step) => modelsFor(value, stage, step).includes(index))
        .map((step) => step.id),
    );
    return [{ ...column, steps }];
  });
  return aliases.length ? aliases : null;
}

export type ColumnAliases = ReturnType<typeof columnAliases>;

export function matchingColumns(entry: RosterEntry, aliases?: ColumnAliases) {
  if (!aliases || entry.source !== "review") return [];
  // Paper Review can lower the planning effort without changing columns.
  const adjustedPlan =
    entry.stage === "orientation" && entry.note && entry.effort;
  const ids =
    entry.stage === "orientation"
      ? ["@plan"]
      : entry.stage === "merge"
        ? [COMBINE]
        : entry.stage === "adaptive"
          ? [SPECIALISTS]
          : entry.step_ids;
  return aliases
    .filter(
      (column) =>
        column.provider === entry.provider &&
        (column.effort === entry.effort || adjustedPlan) &&
        (entry.model.mode === "pinned"
          ? entry.model.model === column.model
          : entry.model.mode === "automatic" && !column.model) &&
        ids.some((id) => column.steps.includes(id)),
    )
    .map((column) =>
      column.effort === entry.effort
        ? column.label
        : `${column.label} (${entry.effort} for planning)`,
    );
}
