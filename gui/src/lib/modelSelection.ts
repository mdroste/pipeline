// What a conversation's saved model and thinking level mean against the
// connection's catalog. Shared by the model picker and the second model.
import { isApiProvider, type ConversationProvider } from "./workspaceProviders";
import { localModelLabel } from "./localModels";
import {
  effortLabel,
  thinkingOptions,
  type ThinkingLevel,
} from "./thinkingLevels";
import type { WorkspaceModel } from "./workbench/runtimeTypes";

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
  const levels: ThinkingLevel[] = supported.map((item) => ({
    level: item.reasoningEffort,
    description: item.description,
  }));
  const unsetThinking = {
    label: selected?.defaultReasoningEffort
      ? `Default · ${effortLabel(selected.defaultReasoningEffort)}`
      : "Default",
  };
  return {
    supported,
    unknownModel,
    unknownEffort,
    levels,
    unsetThinking,
    effortOptions: thinkingOptions({
      value: effort,
      levels,
      unset: unsetThinking,
    }),
    modelName: model
      ? (selected?.displayName ?? localModelLabel(model))
      : "Auto",
    shownEffort: effort || selected?.defaultReasoningEffort || "",
    thinkingHint: !model
      ? "Uses your connection’s default. Choose a model to set a level."
      : !supported.length
        ? selected
          ? "This model does not offer adjustable thinking."
          : "Choose an available model to set a level."
        : unknownEffort
          ? `${effortLabel(effort)} is not offered for this model. Choose another level.`
          : null,
  };
}
