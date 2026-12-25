import { appEvents } from "../../lib/appEvents";
import { settingsClient } from "../../lib/settingsClient";
import { useState, useEffect, useMemo, useRef } from "react";

import type { Settings } from "../../lib/settingsTypes";

import { useProviderCatalogs } from "./useProviderCatalogs";
import { readinessKey } from "./readiness";
import { workbenchErrorMessage } from "../../lib/workbenchError";
const AUTOSAVE_DELAY_MS = 400;
/** `readiness` is false when the save cannot change what the dependency check finds. */
export type SystemChange = { readiness: boolean };
export function useSettingsDraft(
  onSystemChange?: (change?: SystemChange) => void,
) {
  const [settings, setSettings] = useState<Settings | null>(null);
  const [savedSettingsSnapshot, setSavedSettingsSnapshot] = useState<
    string | null
  >(null);
  const [loading, setLoading] = useState(true);
  const [saving, setSaving] = useState(false);
  const [saved, setSaved] = useState(false);
  // `draft` marks a failed autosave: it stops applying once the draft is back
  // to what is on disk. Other failures, such as discarding a key, stay shown.
  const [saveFailure, setSaveFailure] = useState<{
    message: string;
    draft: boolean;
  } | null>(null);
  const setSaveError = (message: string | null, draft = false) =>
    setSaveFailure(message === null ? null : { message, draft });
  const [loadError, setLoadError] = useState<string | null>(null);
  const [warnings, setWarnings] = useState<string[]>([]);
  const [undecryptableKeys, setUndecryptableKeys] = useState<string[]>([]);
  const settingsRef = useRef<Settings | null>(settings);
  const saveChainRef = useRef<Promise<void>>(Promise.resolve());
  const latestQueuedSnapshotRef = useRef<string | null>(null);
  const acknowledged = useRef<Settings | null>(null);
  const latestSaveSequenceRef = useRef(0);
  const savedReadinessRef = useRef<string | null>(null);
  const diagnosticsRef = useRef(false);
  settingsRef.current = settings;
  diagnosticsRef.current = warnings.length > 0 || undecryptableKeys.length > 0;
  const dirty =
    settings !== null &&
    savedSettingsSnapshot !== null &&
    JSON.stringify(settings) !== savedSettingsSnapshot;
  const savedValues = useMemo(
    (): Settings | null =>
      savedSettingsSnapshot ? JSON.parse(savedSettingsSnapshot) : null,
    [savedSettingsSnapshot],
  );
  const pendingCredentials = (
    [
      "local_api_key",
      "openai_api_key",
      "anthropic_api_key",
      "google_api_key",
    ] as const
  ).filter(
    (key) => settings && savedValues && settings[key] !== savedValues[key],
  );
  const saveError =
    saveFailure && (!saveFailure.draft || dirty) ? saveFailure.message : null;
  const providerCatalogs = useProviderCatalogs(settings);
  // Clear the "saved" indicator after 2 seconds, with proper cleanup
  useEffect(() => {
    if (!saved) return;
    const timer = setTimeout(() => setSaved(false), 2000);
    return () => clearTimeout(timer);
  }, [saved]);

  const loadGeneration = useRef(0);
  const load = () => {
    const generation = ++loadGeneration.current;
    setLoading(true);
    setLoadError(null);
    return settingsClient
      .load()
      .then((resp) => {
        if (generation !== loadGeneration.current) return;
        providerCatalogs.initialize(resp.settings);
        setSettings(resp.settings);
        acknowledged.current = resp.settings;
        const snapshot = JSON.stringify(resp.settings);
        latestQueuedSnapshotRef.current = snapshot;
        savedReadinessRef.current = readinessKey(resp.settings);
        setSavedSettingsSnapshot(snapshot);
        setWarnings(resp.warnings);
        setUndecryptableKeys(resp.undecryptable_keys ?? []);
        setLoading(false);
      })
      .catch((e) => {
        if (generation !== loadGeneration.current) return;
        console.error("Failed to load settings:", e);
        setLoadError(workbenchErrorMessage(e));
        setLoading(false);
      });
  };
  useEffect(() => {
    void load();
    return () => {
      loadGeneration.current++;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Saving rewrites the settings file, which settles the warnings from loading
  // it, but a stored key that no longer decrypts stays on disk until it is
  // discarded. Read the diagnostics again instead of clearing them; the draft
  // is left alone so edits made meanwhile survive.
  const diagnosticsGeneration = useRef(0);
  const refreshDiagnostics = async () => {
    const generation = ++diagnosticsGeneration.current;
    try {
      const response = await settingsClient.load();
      if (generation !== diagnosticsGeneration.current) return;
      setWarnings(response.warnings);
      setUndecryptableKeys(response.undecryptable_keys ?? []);
    } catch {
      // Keep the stored-key diagnostics: they still block reviews.
      if (generation === diagnosticsGeneration.current) setWarnings([]);
    }
  };

  // Until someone chooses a default, Pipeline works it out from the ChatGPT
  // account. The new value counts as saved, so it is never written back.
  const followDefault = async () => {
    if (settingsRef.current?.default_model_chosen) return;
    try {
      const { preferred_provider } = (await settingsClient.load()).settings;
      const before = acknowledged.current;
      const current = settingsRef.current;
      if (!before || !current || current.default_model_chosen) return;
      const saved = { ...before, preferred_provider };
      const next = { ...current, preferred_provider };
      acknowledged.current = saved;
      const snapshot = JSON.stringify(saved);
      if (JSON.stringify(next) === snapshot)
        latestQueuedSnapshotRef.current = snapshot;
      setSavedSettingsSnapshot(snapshot);
      setSettings(next);
    } catch {
      // The page keeps the default it had; the next load corrects it.
    }
  };

  // The Claude plan notice can be answered on the Welcome card or in the guide
  // while this page is open. Like the default above, that answer is already
  // saved, so the draft takes it without writing it back.
  useEffect(
    () =>
      appEvents.on("claude-plan-notice-changed", ({ claude_plan_notice }) => {
        const before = acknowledged.current;
        const current = settingsRef.current;
        if (!before || !current) return;
        const saved = { ...before, claude_plan_notice };
        const next = { ...current, claude_plan_notice };
        acknowledged.current = saved;
        const snapshot = JSON.stringify(saved);
        if (JSON.stringify(next) === snapshot)
          latestQueuedSnapshotRef.current = snapshot;
        savedReadinessRef.current = readinessKey(saved);
        setSavedSettingsSnapshot(snapshot);
        setSettings(next);
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );

  // A stored key that no longer decrypts blocks every run and cannot be
  // cleared by saving an empty field; discarding it is an explicit action.
  const discardStoredKey = async (provider: string) => {
    try {
      // Share the save queue, but refresh diagnostics only. Reloading the
      // complete settings object would overwrite edits made during this request.
      const operation = saveChainRef.current
        .catch(() => undefined)
        .then(async () => {
          await settingsClient.discardSecret({ provider });
          // An older post-save read must not bring the discarded key back.
          diagnosticsGeneration.current += 1;
          const response = await settingsClient.load();
          setWarnings(response.warnings);
          setUndecryptableKeys(response.undecryptable_keys ?? []);
        });
      saveChainRef.current = operation.catch(() => undefined);
      await operation;
    } catch (cause) {
      setSaveError(workbenchErrorMessage(cause));
    }
  };

  const enqueueSave = (settingsToSave: Settings, force = false) => {
    const savedSnapshot = JSON.stringify(settingsToSave);
    if (!force && latestQueuedSnapshotRef.current === savedSnapshot) return;
    latestQueuedSnapshotRef.current = savedSnapshot;
    const saveSequence = latestSaveSequenceRef.current + 1;
    latestSaveSequenceRef.current = saveSequence;
    setSaving(true);
    setSaved(false);
    setSaveError(null);

    // Serialize saves so a slower, older request can never overwrite a newer
    // edit. Each queued request still captures an immutable settings snapshot.
    saveChainRef.current = saveChainRef.current
      .catch(() => undefined)
      .then(async () => {
        try {
          // Diff against the last successful write *inside* the queue. A delayed
          // autosave must neither replay a key nor drop a previous failed edit.
          const before = acknowledged.current;
          if (!before) throw new Error("Reload Settings before saving.");
          const keys = new Set([
            ...Object.keys(before),
            ...Object.keys(settingsToSave),
          ] as (keyof Settings)[]);
          const changes = Object.fromEntries(
            [...keys]
              .filter(
                (key) =>
                  JSON.stringify(settingsToSave[key]) !==
                  JSON.stringify(before[key]),
              )
              .map((key) => [key, settingsToSave[key] ?? null]),
          );
          if (Object.keys(changes).length) {
            await settingsClient.save({
              settings: changes,
              ...("local_api_key" in changes || "local_base_url" in changes
                ? { expectedLocalBaseUrl: before.local_base_url }
                : {}),
            });
          }
          acknowledged.current = settingsToSave;
          setSavedSettingsSnapshot(savedSnapshot);
          setSaved(JSON.stringify(settingsRef.current) === savedSnapshot);
          providerCatalogs.didSave(settingsToSave);
          const readiness = readinessKey(settingsToSave);
          onSystemChange?.({
            readiness: readiness !== savedReadinessRef.current,
          });
          savedReadinessRef.current = readiness;
          if (diagnosticsRef.current) void refreshDiagnostics();
        } catch (e) {
          console.error("Failed to save settings:", e);
          if (latestSaveSequenceRef.current === saveSequence) {
            // This value never reached disk, so it no longer counts as queued:
            // reverting and making the same edit again must save it.
            latestQueuedSnapshotRef.current = null;
            setSaveError(workbenchErrorMessage(e), true);
          }
        } finally {
          if (latestSaveSequenceRef.current === saveSequence) {
            setSaving(false);
          }
        }
      });
  };

  useEffect(() => {
    if (!settings || !dirty) return;
    setSaved(false);
    setSaveError(null);
    const snapshot = JSON.stringify(settings);
    if (latestQueuedSnapshotRef.current === snapshot) return;
    const timer = window.setTimeout(
      () => enqueueSave(settings),
      AUTOSAVE_DELAY_MS,
    );
    return () => window.clearTimeout(timer);
  }, [dirty, settings]);

  const retrySave = () => {
    if (settings) enqueueSave(settings, true);
  };

  return {
    settings,
    setSettings,
    loading,
    loadError,
    saving,
    saved,
    dirty,
    saveError,
    warnings,
    undecryptableKeys,
    discardStoredKey,
    followDefault,
    pendingCredentials,
    retrySave,
    retryLoad: load,
    providerCatalogs,
  };
}
