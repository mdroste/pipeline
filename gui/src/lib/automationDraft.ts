// Automation builders keep their drafts on this device. A builder writes its
// draft only once the researcher has edited the form (or reopened a saved
// draft), so opening and closing a builder leaves nothing behind. A saved
// draft is not an unsaved change: builders report themselves dirty only when
// the draft could not be saved or a preparation is still running.
import { useEffect, useState } from "react";
export const automationDraftKey = (kind: string) =>
  `pipeline.automation.${kind}.draft.v1`;
/**
 * A saved draft, or null. A draft that still holds only the builder's
 * defaults (an earlier version saved those on open) counts as none.
 */
export function readAutomationDraft<T>(
  key: string,
  valid: (value: T) => boolean,
  untouched?: (value: T) => boolean,
): T | null {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? "null") as T | null;
    if (!value || !valid(value)) return null;
    if (untouched?.(value)) {
      clearAutomationDraft(key);
      return null;
    }
    return value;
  } catch {
    return null;
  }
}
export function clearAutomationDraft(key: string) {
  try {
    localStorage.removeItem(key);
  } catch {
    /* Keep the live form usable. */
  }
}
/** Save the draft while `edited` is true. Returns the save error, if any. */
export function useAutomationDraft(
  key: string,
  value: unknown,
  edited: boolean,
) {
  const [error, setError] = useState("");
  const encoded = JSON.stringify(value);
  useEffect(() => {
    if (!edited) return;
    try {
      localStorage.setItem(key, encoded);
      setError("");
    } catch {
      setError(
        "Could not save this draft on this device. Keep this page open until you preview the automation.",
      );
    }
  }, [key, encoded, edited]);
  return error;
}
