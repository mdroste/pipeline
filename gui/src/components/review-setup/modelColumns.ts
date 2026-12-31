// Column labels are presentation only. Assignments stay indexed by position,
// including two otherwise identical models that handle different steps.
import {
  connectionDescription,
  reviewConnectionId,
} from "../../lib/connections";
import { reviewModelText } from "../../lib/modelChoice";
import { gridModels } from "../../lib/modelGrid";
import type {
  ModelCatalog,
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
