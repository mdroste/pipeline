/** Thinking levels for the models New review can use. */
import { effortOptions } from "./providers";
import type { ModelCatalog, ReviewModelChoice } from "./reviewModelTypes";

/** Levels to offer before a provider's own model list has loaded. */
const FALLBACK: Record<string, string[]> = {
  claude: ["low", "medium", "high", "max"],
  codex: ["low", "medium", "high"],
};

export const fallbackLevels = (provider: string): string[] =>
  FALLBACK[provider] ?? [];

/** The levels a model lists; none when it lists none. */
export function thinkingLevels(
  choice: Pick<ReviewModelChoice, "provider" | "model">,
  catalog: ModelCatalog | undefined,
): string[] {
  return effortOptions(
    catalog,
    choice.model ? { mode: "pinned", model: choice.model } : undefined,
    fallbackLevels(choice.provider),
  );
}

/** An added model from the review model's provider can't be left on its
 *  default: an unset level there means the review model's level. */
export function needsThinking(
  choice: ReviewModelChoice,
  review: ReviewModelChoice | null,
): boolean {
  return !!review?.effort && review.provider === choice.provider;
}

/** Keep the thinking level a model offers; replace one it doesn't. */
export function fitThinking(
  choice: ReviewModelChoice,
  review: ReviewModelChoice | null,
  catalog: ModelCatalog | undefined,
): ReviewModelChoice {
  const levels = thinkingLevels(choice, catalog);
  if (levels.includes(choice.effort)) return choice;
  if (!needsThinking(choice, review) || !levels.length)
    return choice.effort ? { ...choice, effort: "" } : choice;
  const usual = catalog?.models
    .find((model) => model.id === choice.model)
    ?.default_effort?.trim();
  const effort =
    [usual, review?.effort, "medium"].find(
      (level) => !!level && levels.includes(level),
    ) ?? levels[0];
  return { ...choice, effort };
}
