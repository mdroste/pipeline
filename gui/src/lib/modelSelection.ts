// What a conversation's saved model and thinking level mean against the
// connection's catalog. Shared by the model picker and the second model.
import { isApiProvider, type ConversationProvider } from "./workspaceProviders";
import type { SelectOption } from "../ui/Select";
import { localModelLabel } from "./localModels";
import type { WorkspaceModel } from "./workbench/runtimeTypes";

/** A thinking level as the picker names it. */
export const effortLabel = (value: string) =>
  ({
    none: "None",
    minimal: "Minimal",
    low: "Low",
    medium: "Medium",
    high: "High",
    xhigh: "Extra high",
    max: "Maximum",
    ultra: "Ultra",
  })[value] ?? value;

/** What the saved choices mean against the current catalog. */
export function describeSelection(
  models: WorkspaceModel[],
  model: string,
  effort: string,
  runtime: ConversationProvider,
) {
  // Automatic may also include connection defaults; do not infer an effective
  // model from the catalog's isDefault flag when the connection has overrides.
  const selected = models.find((item) => item.model === model);
  const supported = selected?.supportedReasoningEfforts ?? [];
  const unknownModel = Boolean(model) && !selected && !isApiProvider(runtime);
  const unknownEffort =
    Boolean(effort) &&
    !supported.some((item) => item.reasoningEffort === effort);
  const effortOptions: SelectOption[] = [
    {
      value: "",
      label: selected?.defaultReasoningEffort
        ? `Default · ${effortLabel(selected.defaultReasoningEffort)}`
        : "Default",
    },
    ...(unknownEffort
      ? [{ value: effort, label: `${effortLabel(effort)} · unavailable` }]
      : []),
    ...supported.map((item) => ({
      value: item.reasoningEffort,
      label: effortLabel(item.reasoningEffort),
      description:
        item.description !== effortLabel(item.reasoningEffort)
          ? item.description
          : undefined,
    })),
  ];
  return {
    supported,
    unknownModel,
    unknownEffort,
    effortOptions,
    modelName: model
      ? (selected?.displayName ?? localModelLabel(model))
      : "Auto",
    shownEffort: effort || selected?.defaultReasoningEffort || "",
    thinkingHint: !model
      ? "Uses your connection's default. Choose a model to set a level."
      : !supported.length
        ? selected
          ? "This model does not offer adjustable thinking."
          : "Choose an available model to set a level."
        : unknownEffort
          ? `${effortLabel(effort)} is not offered for this model. Choose another level.`
          : null,
  };
}
