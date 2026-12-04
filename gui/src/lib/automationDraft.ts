import { useEffect, useState } from "react";
export const automationDraftKey = (kind: string) =>
  `pipeline.automation.${kind}.draft.v1`;
export function readAutomationDraft<T>(
  key: string,
  valid: (value: T) => boolean,
): T | null {
  try {
    const value = JSON.parse(localStorage.getItem(key) ?? "null") as T | null;
    return value && valid(value) ? value : null;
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
export function useAutomationDraft(key: string, value: unknown) {
  const [error, setError] = useState("");
  const encoded = JSON.stringify(value);
  useEffect(() => {
    try {
      localStorage.setItem(key, encoded);
      setError("");
    } catch {
      setError(
        "Could not save this draft on this device. Keep this page open until you preview the automation.",
      );
    }
  }, [key, encoded]);
  return error;
}
