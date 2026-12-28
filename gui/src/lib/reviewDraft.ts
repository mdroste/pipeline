// Whether New review holds something the researcher would lose. The page keeps
// a copy of the models in Settings and lasts after a review starts, so its
// values alone don't say.

import { normalizeAuthorNote } from "./authorNote";
import type { RunModelOverrides } from "./reviewModelTypes";
import type { PrimaryInputSelection } from "./workflowTypes";

/** True while `value` is still the untouched copy of Settings in `seed`. */
export function followsSeed(
  value: RunModelOverrides | null,
  seed: string | null,
) {
  if (!value || seed === null) return false;
  const { extraction_method: _method, pangram: _pangram, ...models } = value;
  return JSON.stringify(models) === seed;
}

/** What the researcher filled in, as one value to compare, or null when the
 *  page holds only its defaults. */
export function filledReview(draft: {
  inputSelection: PrimaryInputSelection | null;
  attachments: string[];
  authorNote: string;
  setupInputs: Record<string, string>;
  matchWriting: boolean;
  parallelOverrides: RunModelOverrides | null;
  parallelOverridesSeed: string | null;
  /** Run options are being entered. */
  optionsOpen: boolean;
}): string | null {
  const note = normalizeAuthorNote(draft.authorNote);
  const inputs = Object.entries(draft.setupInputs)
    .filter(([, path]) => path.trim())
    .sort(([a], [b]) => a.localeCompare(b));
  const models = followsSeed(
    draft.parallelOverrides,
    draft.parallelOverridesSeed,
  )
    ? null
    : draft.parallelOverrides;
  if (
    !draft.inputSelection &&
    !draft.attachments.length &&
    !note &&
    inputs.length === 0 &&
    !models &&
    !draft.optionsOpen
  )
    return null;
  // Writing style alone starts nothing, but changing it changes a filled page.
  return JSON.stringify([
    draft.inputSelection,
    draft.attachments,
    note,
    inputs,
    models,
    draft.matchWriting,
    draft.optionsOpen,
  ]);
}
