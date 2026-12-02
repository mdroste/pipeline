/** Preferences must never make a live conversation unavailable. */
export function readOptionalPreference(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function writeOptionalPreference(key: string, value: string | null) {
  try {
    if (value === null) localStorage.removeItem(key);
    else localStorage.setItem(key, value);
  } catch {
    // Keep the current in-memory selection when browser storage is unavailable.
  }
}
