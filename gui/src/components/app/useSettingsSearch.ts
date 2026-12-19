// Settings for app search: the same index the Settings page searches, read
// only once the researcher types. Settings load once per search dialog.

import { useEffect, useMemo, useState } from "react";
import { readAppPreferences } from "../../lib/appPreferences";
import { settingsClient } from "../../lib/settingsClient";
import type { Settings } from "../../lib/settingsTypes";
import { readThemePreference } from "../../lib/theme";
import {
  searchSettings,
  settingsSearchEntries,
  type SettingsSearchEntry,
} from "../settings/search";
import { useParserControls } from "../settings/useParserControls";

const NONE: SettingsSearchEntry[] = [];

export function useSettingsSearch(query: string, enabled: boolean) {
  const searching = enabled && query.trim().length > 0;
  const controls = useParserControls(searching);
  const [settings, setSettings] = useState<Settings | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!searching || settings) return;
    let live = true;
    setFailed(false);
    settingsClient.load().then(
      (response) => {
        if (live) setSettings(response.settings);
      },
      () => {
        if (live) setFailed(true);
      },
    );
    return () => {
      live = false;
    };
  }, [searching, settings, attempt]);
  const results = useMemo(
    () =>
      settings && searching
        ? searchSettings(
            settingsSearchEntries(
              settings,
              readAppPreferences(),
              readThemePreference(localStorage),
              controls,
            ),
            query,
          )
        : NONE,
    [settings, searching, query, controls],
  );
  return {
    results,
    failed: searching && failed,
    retry: () => setAttempt((value) => value + 1),
  };
}
